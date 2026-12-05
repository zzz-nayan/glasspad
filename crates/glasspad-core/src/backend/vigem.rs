use std::mem;
use std::os::windows::io::AsRawHandle;
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use vigem_client::{
    Client, DS4Report, TargetId, XButtons, XGamepad, Xbox360Wired,
};
use winapi::shared::ntdef::HANDLE;
use winapi::shared::winerror;
use winapi::um::errhandlingapi::GetLastError;
use winapi::um::handleapi::CloseHandle;
use winapi::um::ioapiset::{CancelIoEx, DeviceIoControl, GetOverlappedResult};
use winapi::um::minwinbase::OVERLAPPED;
use winapi::um::synchapi::CreateEventW;

use crate::backend::{BackendCapabilities, BackendError, ControllerBackend, FeedbackEvent, TargetKind};
use crate::input::{CanonicalButton, CanonicalState, TouchSample};

const IOCTL_PLUGIN_TARGET: u32 = 0x2AA004;
const IOCTL_UNPLUG_TARGET: u32 = 0x2AA008;
const IOCTL_WAIT_DEVICE_READY: u32 = 0x2AA010;
const IOCTL_DS4_SUBMIT_REPORT: u32 = 0x2AA80C;
const IOCTL_DS4_REQUEST_NOTIFICATION: u32 = 0x2AE810;
const TARGET_TYPE_DUALSHOCK4_WIRED: i32 = 2;

#[repr(C)]
struct PluginTarget {
    size: u32,
    serial_no: u32,
    target_type: i32,
    vendor_id: u16,
    product_id: u16,
}

#[repr(C)]
struct SerialIoctl {
    size: u32,
    serial_no: u32,
}

#[repr(C, packed)]
#[derive(Clone, Copy)]
pub struct Ds4SubmitReportEx {
    pub size: u32,
    pub serial_no: u32,
    pub report: [u8; 63],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Ds4SubmitReportLegacy {
    size: u32,
    serial_no: u32,
    report: DS4Report,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Ds4RequestNotification {
    size: u32,
    serial_no: u32,
    large_motor: u8,
    small_motor: u8,
    red: u8,
    green: u8,
    blue: u8,
}

struct Ds4ExDevice {
    client: Client,
    event: HANDLE,
    serial_no: u32,
    touch_counter: u8,
    report_counter: u8,
    ex_mode_supported: Option<bool>,
    notify_stop: Arc<AtomicBool>,
    notify_thread: Option<JoinHandle<()>>,
}

unsafe impl Send for Ds4ExDevice {}

impl Ds4ExDevice {
    fn connect(feedback_tx: Option<Sender<FeedbackEvent>>) -> Result<Self, BackendError> {
        let client = Client::connect().map_err(|e| BackendError::Driver(e.to_string()))?;
        let event = unsafe { CreateEventW(ptr::null_mut(), 0, 0, ptr::null()) };
        if event.is_null() {
            return Err(BackendError::Driver("CreateEventW failed".to_string()));
        }

        let device = client.as_raw_handle() as HANDLE;
        let mut plugin = PluginTarget {
            size: mem::size_of::<PluginTarget>() as u32,
            serial_no: 1,
            target_type: TARGET_TYPE_DUALSHOCK4_WIRED,
            vendor_id: 0x054C,
            product_id: 0x09CC,
        };

        while unsafe { ioctl_in(device, event, IOCTL_PLUGIN_TARGET, &mut plugin) }.is_err() {
            plugin.serial_no += 1;
            if plugin.serial_no >= u16::MAX as u32 {
                unsafe { CloseHandle(event) };
                return Err(BackendError::Driver("no free ViGEmBus slot".to_string()));
            }
        }

        let mut wait = SerialIoctl {
            size: mem::size_of::<SerialIoctl>() as u32,
            serial_no: plugin.serial_no,
        };
        if let Err(err) = unsafe { ioctl_in(device, event, IOCTL_WAIT_DEVICE_READY, &mut wait) } {
            if err != winerror::ERROR_INVALID_PARAMETER {
                let mut unplug = SerialIoctl {
                    size: mem::size_of::<SerialIoctl>() as u32,
                    serial_no: plugin.serial_no,
                };
                let _ = unsafe { ioctl_in(device, event, IOCTL_UNPLUG_TARGET, &mut unplug) };
                unsafe { CloseHandle(event) };
                return Err(BackendError::Driver(format!("WaitDeviceReady failed: {err}")));
            }
        }

        // ViGEmBus 1.16.x accepts IOCTL_DS4_SUBMIT_REPORT with Size=71 without erroring
        // yet silently drops EX reports; EX is only supported on ViGEmBus >= 1.17.
        // Also ViGEmBus 1.16.x does not block in IOCTL_WAIT_DEVICE_READY, so give Windows
        // HID enumeration a short settle window before the first report.
        let ex_mode_supported = if vigem_driver_at_least(1, 17) {
            None
        } else {
            std::thread::sleep(std::time::Duration::from_millis(250));
            Some(false)
        };

        let notify_stop = Arc::new(AtomicBool::new(false));
        let notify_thread = feedback_tx.map(|tx| {
            let stop_flag = Arc::clone(&notify_stop);
            let raw_device = device as isize;
            let serial_no = plugin.serial_no;
            thread::spawn(move || {
                ds4_notification_loop(raw_device as HANDLE, serial_no, stop_flag, tx);
            })
        });

        Ok(Self {
            client,
            event,
            serial_no: plugin.serial_no,
            touch_counter: 0,
            report_counter: 0,
            ex_mode_supported,
            notify_stop,
            notify_thread,
        })
    }

    fn update(&mut self, state: &CanonicalState) -> Result<(), BackendError> {
        let device = self.client.as_raw_handle() as HANDLE;

        if self.ex_mode_supported != Some(false) {
            self.report_counter = (self.report_counter + 1) & 0x3F;
            if state.touchpad.map(|t| t.active).unwrap_or(false) {
                self.touch_counter = self.touch_counter.wrapping_add(1);
            }
            let report = pack_ds4_ex(state, self.report_counter, self.touch_counter);
            let mut req = Ds4SubmitReportEx {
                size: mem::size_of::<Ds4SubmitReportEx>() as u32,
                serial_no: self.serial_no,
                report,
            };
            match unsafe { ioctl_in(device, self.event, IOCTL_DS4_SUBMIT_REPORT, &mut req) } {
                Ok(()) => {
                    self.ex_mode_supported = Some(true);
                    return Ok(());
                }
                Err(err) if err == winerror::ERROR_INVALID_PARAMETER && self.ex_mode_supported.is_none() => {
                    // Older ViGEmBus (<1.17) fallback to standard 9-byte DS4 report
                    self.ex_mode_supported = Some(false);
                }
                Err(err) => {
                    return Err(BackendError::Driver(format!("DS4SubmitReportEx failed: {err}")));
                }
            }
        }

        let mut legacy = Ds4SubmitReportLegacy {
            size: mem::size_of::<Ds4SubmitReportLegacy>() as u32,
            serial_no: self.serial_no,
            report: pack_ds4(state),
        };
        unsafe { ioctl_in(device, self.event, IOCTL_DS4_SUBMIT_REPORT, &mut legacy) }
            .map_err(|err| BackendError::Driver(format!("DS4SubmitReport failed: {err}")))
    }

    fn unplug(&mut self) -> Result<(), BackendError> {
        self.notify_stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.notify_thread.take() {
            let dev = self.client.as_raw_handle() as HANDLE;
            unsafe {
                let _ = CancelIoEx(dev, ptr::null_mut());
            }
            let _ = handle.join();
        }
        if self.serial_no == 0 {
            return Ok(());
        }
        let device = self.client.as_raw_handle() as HANDLE;
        let mut unplug = SerialIoctl {
            size: mem::size_of::<SerialIoctl>() as u32,
            serial_no: self.serial_no,
        };
        let res = unsafe { ioctl_in(device, self.event, IOCTL_UNPLUG_TARGET, &mut unplug) };
        self.serial_no = 0;
        res.map_err(|err| BackendError::Driver(format!("DS4 unplug failed: {err}")))
    }
}

impl Drop for Ds4ExDevice {
    fn drop(&mut self) {
        let _ = self.unplug();
        if !self.event.is_null() {
            unsafe { CloseHandle(self.event) };
            self.event = ptr::null_mut();
        }
    }
}

fn ds4_notification_loop(
    device: HANDLE,
    serial_no: u32,
    stop: Arc<AtomicBool>,
    tx: Sender<FeedbackEvent>,
) {
    let event = unsafe { CreateEventW(ptr::null_mut(), 0, 0, ptr::null()) };
    if event.is_null() {
        return;
    }

    while !stop.load(Ordering::Relaxed) {
        let mut notif = Ds4RequestNotification {
            size: mem::size_of::<Ds4RequestNotification>() as u32,
            serial_no,
            large_motor: 0,
            small_motor: 0,
            red: 0,
            green: 0,
            blue: 0,
        };
        let mut transferred = 0u32;
        let mut overlapped: OVERLAPPED = unsafe { mem::zeroed() };
        overlapped.hEvent = event;

        let ok = unsafe {
            DeviceIoControl(
                device,
                IOCTL_DS4_REQUEST_NOTIFICATION,
                &mut notif as *mut _ as _,
                mem::size_of::<Ds4RequestNotification>() as u32,
                &mut notif as *mut _ as _,
                mem::size_of::<Ds4RequestNotification>() as u32,
                &mut transferred,
                &mut overlapped,
            )
        };
        if ok == 0 {
            let err = unsafe { GetLastError() };
            if err != winerror::ERROR_IO_PENDING {
                break;
            }
            let wait_ok = unsafe { GetOverlappedResult(device, &mut overlapped, &mut transferred, 1) };
            if wait_ok == 0 {
                break;
            }
        }
        if stop.load(Ordering::Relaxed) {
            break;
        }

        let _ = tx.send(FeedbackEvent::Rumble {
            large_motor: notif.large_motor,
            small_motor: notif.small_motor,
        });
        let _ = tx.send(FeedbackEvent::Lightbar {
            r: notif.red,
            g: notif.green,
            b: notif.blue,
        });
    }

    unsafe {
        CloseHandle(event);
    }
}

unsafe fn ioctl_in<T>(device: HANDLE, event: HANDLE, code: u32, payload: &mut T) -> Result<(), u32> {
    let mut transferred = 0u32;
    let mut overlapped: OVERLAPPED = mem::zeroed();
    overlapped.hEvent = event;

    DeviceIoControl(
        device,
        code,
        payload as *mut T as _,
        mem::size_of::<T>() as u32,
        ptr::null_mut(),
        0,
        &mut transferred,
        &mut overlapped,
    );

    if GetOverlappedResult(device, &mut overlapped, &mut transferred, 1) == 0 {
        return Err(GetLastError());
    }
    Ok(())
}

/// Checks installed `ViGEmBus.sys` file version (`>= min_major.min_minor`).
fn vigem_driver_at_least(min_major: u16, min_minor: u16) -> bool {
    #[repr(C)]
    struct VsFixedFileInfo {
        dw_signature: u32,
        dw_struc_version: u32,
        dw_file_version_ms: u32,
        dw_file_version_ls: u32,
        _rest: [u32; 9],
    }
    #[link(name = "version")]
    extern "system" {
        fn GetFileVersionInfoSizeW(filename: *const u16, handle: *mut u32) -> u32;
        fn GetFileVersionInfoW(
            filename: *const u16,
            handle: u32,
            len: u32,
            data: *mut u8,
        ) -> i32;
        fn VerQueryValueW(
            block: *const u8,
            sub_block: *const u16,
            buffer: *mut *const VsFixedFileInfo,
            len: *mut u32,
        ) -> i32;
    }

    let sys_root = std::env::var_os("SystemRoot")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from(r"C:\Windows"));
    let sys_path = sys_root.join("System32").join("drivers").join("ViGEmBus.sys");
    let mut wide_path: Vec<u16> = sys_path
        .to_string_lossy()
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();

    unsafe {
        let mut unused_handle = 0u32;
        let info_size = GetFileVersionInfoSizeW(wide_path.as_ptr(), &mut unused_handle);
        if info_size == 0 {
            return false;
        }
        let mut buf = vec![0u8; info_size as usize];
        if GetFileVersionInfoW(wide_path.as_mut_ptr(), 0, info_size, buf.as_mut_ptr()) == 0 {
            return false;
        }
        let sub_block: [u16; 2] = [b'\\' as u16, 0];
        let mut ffi_ptr: *const VsFixedFileInfo = ptr::null();
        let mut ffi_len = 0u32;
        if VerQueryValueW(buf.as_ptr(), sub_block.as_ptr(), &mut ffi_ptr, &mut ffi_len) == 0
            || ffi_ptr.is_null()
            || ffi_len < mem::size_of::<VsFixedFileInfo>() as u32
        {
            return false;
        }
        let ffi = &*ffi_ptr;
        if ffi.dw_signature != 0xFEEF_04BD {
            return false;
        }
        let major = (ffi.dw_file_version_ms >> 16) as u16;
        let minor = (ffi.dw_file_version_ms & 0xFFFF) as u16;
        (major, minor) >= (min_major, min_minor)
    }
}

enum VigemTarget {
    Xbox(Xbox360Wired<Client>),
    Ds4(Ds4ExDevice),
}

/// ViGEmBus-backed virtual controller supporting Xbox (360 / Series via XInput)
/// and DualShock 4 (with extended 63-byte HID touchpad reports), live Xbox rumble,
/// and clean unplug on `Drop`.
pub struct VigemBackend {
    target: Option<VigemTarget>,
    kind: TargetKind,
    _notify_thread: Option<JoinHandle<()>>,
}

impl VigemBackend {
    /// Probes whether the ViGEmBus driver is installed and reachable.
    pub fn probe_driver() -> Result<(), BackendError> {
        let _client = Client::connect().map_err(|e| BackendError::Driver(e.to_string()))?;
        Ok(())
    }

    pub fn connect(
        kind: TargetKind,
        feedback_tx: Option<Sender<FeedbackEvent>>,
    ) -> Result<Self, BackendError> {
        match kind {
            TargetKind::Xbox360 | TargetKind::XboxSeries => {
                let client = Client::connect().map_err(|e| BackendError::Driver(e.to_string()))?;
                let mut pad = Xbox360Wired::new(client, TargetId::XBOX360_WIRED);
                pad.plugin().map_err(|e| BackendError::Driver(e.to_string()))?;
                pad.wait_ready().map_err(|e| BackendError::Driver(e.to_string()))?;

                let notify_thread = if let Some(tx) = feedback_tx {
                    pad.request_notification().ok().map(|req| {
                        req.spawn_thread(move |_, notif| {
                            let _ = tx.send(FeedbackEvent::Rumble {
                                large_motor: notif.large_motor,
                                small_motor: notif.small_motor,
                            });
                            let _ = tx.send(FeedbackEvent::Led {
                                player_index: notif.led_number,
                            });
                        })
                    })
                } else {
                    None
                };

                Ok(Self {
                    target: Some(VigemTarget::Xbox(pad)),
                    kind,
                    _notify_thread: notify_thread,
                })
            }
            TargetKind::DualShock4 => {
                let pad = Ds4ExDevice::connect(feedback_tx)?;
                Ok(Self {
                    target: Some(VigemTarget::Ds4(pad)),
                    kind,
                    _notify_thread: None,
                })
            }
            other => Err(BackendError::UnsupportedTarget(other)),
        }
    }
}

impl ControllerBackend for VigemBackend {
    fn capabilities(&self) -> BackendCapabilities {
        BackendCapabilities {
            target: self.kind,
            supports_rumble: matches!(
                self.kind,
                TargetKind::Xbox360 | TargetKind::XboxSeries | TargetKind::DualShock4
            ),
            supports_analog_triggers: true,
            supports_imu: false,
        }
    }

    fn submit(&mut self, state: &CanonicalState) -> Result<(), BackendError> {
        let Some(target) = self.target.as_mut() else {
            return Ok(());
        };

        match target {
            VigemTarget::Xbox(pad) => {
                let report = pack_xinput(state);
                pad.update(&report).map_err(|e| BackendError::Driver(e.to_string()))
            }
            VigemTarget::Ds4(pad) => pad.update(state),
        }
    }

    fn unplug(&mut self) -> Result<(), BackendError> {
        if let Some(target) = self.target.take() {
            match target {
                VigemTarget::Xbox(mut pad) => {
                    pad.unplug().map_err(|e| BackendError::Driver(e.to_string()))?
                }
                VigemTarget::Ds4(mut pad) => pad.unplug()?,
            }
        }
        Ok(())
    }
}

impl Drop for VigemBackend {
    fn drop(&mut self) {
        let _ = self.unplug();
    }
}

/// Converts a `CanonicalState` into a ViGEm `XGamepad` report.
pub fn pack_xinput(state: &CanonicalState) -> XGamepad {
    let mut buttons = 0u16;
    if state.is_pressed(CanonicalButton::DpadUp) { buttons |= XButtons::UP; }
    if state.is_pressed(CanonicalButton::DpadDown) { buttons |= XButtons::DOWN; }
    if state.is_pressed(CanonicalButton::DpadLeft) { buttons |= XButtons::LEFT; }
    if state.is_pressed(CanonicalButton::DpadRight) { buttons |= XButtons::RIGHT; }
    if state.is_pressed(CanonicalButton::Start) { buttons |= XButtons::START; }
    if state.is_pressed(CanonicalButton::Select) { buttons |= XButtons::BACK; }
    if state.is_pressed(CanonicalButton::L3) { buttons |= XButtons::LTHUMB; }
    if state.is_pressed(CanonicalButton::R3) { buttons |= XButtons::RTHUMB; }
    if state.is_pressed(CanonicalButton::L1) { buttons |= XButtons::LB; }
    if state.is_pressed(CanonicalButton::R1) { buttons |= XButtons::RB; }
    if state.is_pressed(CanonicalButton::Guide) { buttons |= XButtons::GUIDE; }
    if state.is_pressed(CanonicalButton::South) { buttons |= XButtons::A; }
    if state.is_pressed(CanonicalButton::East) { buttons |= XButtons::B; }
    if state.is_pressed(CanonicalButton::West) { buttons |= XButtons::X; }
    if state.is_pressed(CanonicalButton::North) { buttons |= XButtons::Y; }

    XGamepad {
        buttons: XButtons(buttons),
        left_trigger: state.lt,
        right_trigger: state.rt,
        thumb_lx: state.lx,
        thumb_ly: state.ly,
        thumb_rx: state.rx,
        thumb_ry: state.ry,
    }
}

/// Computes the 4-bit DS4 D-Pad hat switch value (`0=N .. 7=NW`, `8=Neutral`).
pub fn ds4_dpad_hat(up: bool, down: bool, left: bool, right: bool) -> u16 {
    let v = match (up, down) {
        (true, false) => -1,
        (false, true) => 1,
        _ => 0,
    };
    let h = match (left, right) {
        (true, false) => -1,
        (false, true) => 1,
        _ => 0,
    };
    match (v, h) {
        (-1, 0) => 0x0,
        (-1, 1) => 0x1,
        (0, 1) => 0x2,
        (1, 1) => 0x3,
        (1, 0) => 0x4,
        (1, -1) => 0x5,
        (0, -1) => 0x6,
        (-1, -1) => 0x7,
        _ => 0x8,
    }
}

/// Converts a `CanonicalState` into a basic 9-byte ViGEm `DS4Report` (fallback).
pub fn pack_ds4(state: &CanonicalState) -> DS4Report {
    let (buttons, special) = encode_ds4_buttons(state);
    DS4Report {
        buttons,
        special,
        thumb_lx: ((state.lx as i32 + 32768) >> 8) as u8,
        thumb_ly: ((32767 - state.ly as i32) >> 8) as u8,
        thumb_rx: ((state.rx as i32 + 32768) >> 8) as u8,
        thumb_ry: ((32767 - state.ry as i32) >> 8) as u8,
        trigger_l: state.lt,
        trigger_r: state.rt,
    }
}

/// Packs a full 63-byte DualShock 4 HID input report (`DS4_REPORT_EX`) with 12-bit touchpad X/Y.
pub fn pack_ds4_ex(state: &CanonicalState, report_counter: u8, touch_counter: u8) -> [u8; 63] {
    let mut out = [0u8; 63];
    let (buttons, special) = encode_ds4_buttons(state);
    let btns_le = buttons.to_le_bytes();

    out[0] = ((state.lx as i32 + 32768) >> 8) as u8;
    out[1] = ((32767 - state.ly as i32) >> 8) as u8;
    out[2] = ((state.rx as i32 + 32768) >> 8) as u8;
    out[3] = ((32767 - state.ry as i32) >> 8) as u8;
    out[4] = btns_le[0];
    out[5] = btns_le[1];
    out[6] = (special & 0x03) | ((report_counter & 0x3F) << 2);
    out[7] = state.lt;
    out[8] = state.rt;
    // wTimestamp (9..11), bBatteryLvl (11) = 0xFF, gyro/accel (12..24), bBatteryLvlSpecial (29) = 0x1B
    let ts = (report_counter as u16).wrapping_mul(188).to_le_bytes();
    out[9] = ts[0];
    out[10] = ts[1];
    out[11] = 0xFF;
    if let Some(imu) = state.imu {
        out[12..14].copy_from_slice(&imu.gyro_x.to_le_bytes());
        out[14..16].copy_from_slice(&imu.gyro_y.to_le_bytes());
        out[16..18].copy_from_slice(&imu.gyro_z.to_le_bytes());
        out[18..20].copy_from_slice(&imu.accel_x.to_le_bytes());
        out[20..22].copy_from_slice(&imu.accel_y.to_le_bytes());
        out[22..24].copy_from_slice(&imu.accel_z.to_le_bytes());
    } else {
        // Resting gravity on Y axis (~1g = 8192 in DS4 accel units)
        out[20..22].copy_from_slice(&8192i16.to_le_bytes());
    }
    out[29] = 0x1B;

    // Touchpad section (bTouchPacketsN + sCurrentTouch)
    let touch = state.touchpad.unwrap_or(TouchSample {
        active: false,
        clicked: false,
        tracking_id: 0,
        x: 0,
        y: 0,
    });
    out[32] = 1; // 1 touch packet
    out[33] = touch_counter;
    out[34] = if touch.active {
        touch.tracking_id & 0x7F
    } else {
        0x80 | (touch.tracking_id & 0x7F)
    };
    let tx = touch.x.min(1919);
    let ty = touch.y.min(942);
    out[35] = (tx & 0xFF) as u8;
    out[36] = (((tx >> 8) & 0x0F) | ((ty & 0x0F) << 4)) as u8;
    out[37] = ((ty >> 4) & 0xFF) as u8;

    // Second finger inactive
    out[38] = 0x80;
    // Previous touch slots marked inactive
    out[43] = 0x80;
    out[47] = 0x80;
    out[52] = 0x80;
    out[56] = 0x80;

    out
}

fn encode_ds4_buttons(state: &CanonicalState) -> (u16, u8) {
    let mut buttons = ds4_dpad_hat(
        state.is_pressed(CanonicalButton::DpadUp),
        state.is_pressed(CanonicalButton::DpadDown),
        state.is_pressed(CanonicalButton::DpadLeft),
        state.is_pressed(CanonicalButton::DpadRight),
    );

    if state.is_pressed(CanonicalButton::West) { buttons |= 0x0010; }
    if state.is_pressed(CanonicalButton::South) { buttons |= 0x0020; }
    if state.is_pressed(CanonicalButton::East) { buttons |= 0x0040; }
    if state.is_pressed(CanonicalButton::North) { buttons |= 0x0080; }
    if state.is_pressed(CanonicalButton::L1) { buttons |= 0x0100; }
    if state.is_pressed(CanonicalButton::R1) { buttons |= 0x0200; }
    if state.lt > 20 { buttons |= 0x0400; }
    if state.rt > 20 { buttons |= 0x0800; }
    if state.is_pressed(CanonicalButton::Select) { buttons |= 0x1000; }
    if state.is_pressed(CanonicalButton::Start) { buttons |= 0x2000; }
    if state.is_pressed(CanonicalButton::L3) { buttons |= 0x4000; }
    if state.is_pressed(CanonicalButton::R3) { buttons |= 0x8000; }

    let mut special = 0u8;
    if state.is_pressed(CanonicalButton::Guide) { special |= 0x01; }
    if state.is_pressed(CanonicalButton::Capture) || state.touchpad.map(|t| t.clicked).unwrap_or(false) {
        special |= 0x02;
    }

    (buttons, special)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ds4_neutral_dpad_hat_is_eight() {
        let report = pack_ds4(&CanonicalState::default());
        assert_eq!(report.buttons & 0x000F, 0x8);
        assert_eq!(report.thumb_lx, 128);
        assert_eq!(report.thumb_ly, 127);
    }

    #[test]
    fn ds4_ex_packs_touch_coordinates_and_click() {
        let mut s = CanonicalState::default();
        s.touchpad = Some(TouchSample {
            active: true,
            clicked: true,
            tracking_id: 5,
            x: 1000,
            y: 500,
        });
        let raw = pack_ds4_ex(&s, 2, 9);
        assert_eq!(raw[6] & 0x02, 0x02);
        assert_eq!(raw[32], 1);
        assert_eq!(raw[33], 9);
        assert_eq!(raw[34], 5); // active low bit 7 = 0
        let decoded_x = (raw[35] as u16) | (((raw[36] & 0x0F) as u16) << 8);
        let decoded_y = (((raw[36] >> 4) as u16) & 0x0F) | ((raw[37] as u16) << 4);
        assert_eq!(decoded_x, 1000);
        assert_eq!(decoded_y, 500);
        assert_eq!(mem::size_of::<Ds4SubmitReportEx>(), 71);
    }

    #[test]
    fn ds4_ex_packs_imu_gyro_and_accel() {
        let mut s = CanonicalState::default();
        s.imu = Some(crate::input::ImuSample {
            gyro_x: 1234,
            gyro_y: -567,
            gyro_z: 890,
            accel_x: 100,
            accel_y: 8192,
            accel_z: -250,
        });
        let raw = pack_ds4_ex(&s, 3, 0);
        assert_eq!(i16::from_le_bytes([raw[12], raw[13]]), 1234);
        assert_eq!(i16::from_le_bytes([raw[14], raw[15]]), -567);
        assert_eq!(i16::from_le_bytes([raw[16], raw[17]]), 890);
        assert_eq!(i16::from_le_bytes([raw[18], raw[19]]), 100);
        assert_eq!(i16::from_le_bytes([raw[20], raw[21]]), 8192);
        assert_eq!(i16::from_le_bytes([raw[22], raw[23]]), -250);
    }

    #[test]
    #[ignore = "requires ViGEmBus driver installed on Windows"]
    fn vigem_ds4_ex_hardware_smoke() {
        #[repr(C)]
        struct JoyInfoEx {
            dw_size: u32,
            dw_flags: u32,
            dw_xpos: u32,
            dw_ypos: u32,
            dw_zpos: u32,
            dw_rpos: u32,
            dw_upos: u32,
            dw_vpos: u32,
            dw_buttons: u32,
            dw_button_number: u32,
            dw_pov: u32,
            dw_reserved1: u32,
            dw_reserved2: u32,
        }
        #[link(name = "winmm")]
        extern "system" {
            fn joyGetPosEx(joy_id: u32, pji: *mut JoyInfoEx) -> u32;
        }

        let (tx, _rx) = std::sync::mpsc::channel();
        let mut dev = Ds4ExDevice::connect(Some(tx)).expect("connect DS4");
        eprintln!("connected DS4: ex_mode_supported = {:?}", dev.ex_mode_supported);
        let mut state = CanonicalState::default();
        state.set_button(CanonicalButton::South, true);
        state.lx = 32767;
        state.lt = 220;
        state.touchpad = Some(TouchSample {
            active: true,
            clicked: true,
            tracking_id: 1,
            x: 960,
            y: 470,
        });

        let mut saw_input = false;
        for _attempt in 0..20 {
            dev.update(&state).expect("submit DS4 report");
            std::thread::sleep(std::time::Duration::from_millis(50));
            for id in 0..8u32 {
                let mut info = JoyInfoEx {
                    dw_size: std::mem::size_of::<JoyInfoEx>() as u32,
                    dw_flags: 0xFF,
                    dw_xpos: 0, dw_ypos: 0, dw_zpos: 0, dw_rpos: 0, dw_upos: 0, dw_vpos: 0,
                    dw_buttons: 0, dw_button_number: 0, dw_pov: 0, dw_reserved1: 0, dw_reserved2: 0,
                };
                if unsafe { joyGetPosEx(id, &mut info) } == 0
                    && info.dw_xpos == 65535
                    && (info.dw_buttons & 0x02) != 0
                {
                    saw_input = true;
                    break;
                }
            }
            if saw_input {
                break;
            }
        }
        assert!(saw_input, "expected Windows joyGetPosEx to observe DS4 button and stick input");
        dev.unplug().expect("unplug DS4");
    }

    #[test]
    fn ds4_dpad_diagonals_and_conflicting_axes() {
        assert_eq!(ds4_dpad_hat(true, false, false, false), 0x0);
        assert_eq!(ds4_dpad_hat(true, false, false, true), 0x1);
        assert_eq!(ds4_dpad_hat(false, true, true, false), 0x5);
        assert_eq!(ds4_dpad_hat(true, true, false, false), 0x8);
    }

    #[test]
    fn xinput_maps_canonical_face_and_triggers() {
        let mut s = CanonicalState::default();
        s.set_button(CanonicalButton::South, true);
        s.set_button(CanonicalButton::Guide, true);
        s.lt = 200;
        let xg = pack_xinput(&s);
        assert_eq!(xg.buttons.raw & XButtons::A, XButtons::A);
        assert_eq!(xg.buttons.raw & XButtons::GUIDE, XButtons::GUIDE);
        assert_eq!(xg.left_trigger, 200);
    }
}
