use serde::{Deserialize, Serialize};
use crate::protocol::InputPacket;

/// Backend-agnostic canonical digital buttons covering Xbox, PlayStation, and Switch layouts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(u32)]
pub enum CanonicalButton {
    DpadUp = 1 << 0,
    DpadDown = 1 << 1,
    DpadLeft = 1 << 2,
    DpadRight = 1 << 3,
    Start = 1 << 4,
    Select = 1 << 5,
    L3 = 1 << 6,
    R3 = 1 << 7,
    L1 = 1 << 8,
    R1 = 1 << 9,
    Guide = 1 << 10,
    Capture = 1 << 11,
    South = 1 << 12,
    East = 1 << 13,
    West = 1 << 14,
    North = 1 << 15,
    Paddle1 = 1 << 16,
    Paddle2 = 1 << 17,
    Paddle3 = 1 << 18,
    Paddle4 = 1 << 19,
}

impl CanonicalButton {
    pub const ALL: [CanonicalButton; 20] = [
        CanonicalButton::DpadUp,
        CanonicalButton::DpadDown,
        CanonicalButton::DpadLeft,
        CanonicalButton::DpadRight,
        CanonicalButton::Start,
        CanonicalButton::Select,
        CanonicalButton::L3,
        CanonicalButton::R3,
        CanonicalButton::L1,
        CanonicalButton::R1,
        CanonicalButton::Guide,
        CanonicalButton::Capture,
        CanonicalButton::South,
        CanonicalButton::East,
        CanonicalButton::West,
        CanonicalButton::North,
        CanonicalButton::Paddle1,
        CanonicalButton::Paddle2,
        CanonicalButton::Paddle3,
        CanonicalButton::Paddle4,
    ];

    #[inline]
    pub const fn mask(self) -> u32 {
        self as u32
    }
}

/// DualShock 4 Touchpad finger sample (`0..=1919` x `0..=942`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TouchSample {
    pub active: bool,
    pub clicked: bool,
    pub tracking_id: u8,
    pub x: u16,
    pub y: u16,
}

/// Reserved 6-DOF IMU sample for future Switch Pro / DualSense gyro support.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ImuSample {
    pub gyro_x: i16,
    pub gyro_y: i16,
    pub gyro_z: i16,
    pub accel_x: i16,
    pub accel_y: i16,
    pub accel_z: i16,
}

/// Transport- and driver-agnostic gamepad state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct CanonicalState {
    pub buttons: u32,
    pub lx: i16,
    pub ly: i16,
    pub rx: i16,
    pub ry: i16,
    pub lt: u8,
    pub rt: u8,
    pub touchpad: Option<TouchSample>,
    pub imu: Option<ImuSample>,
    pub sequence: u16,
}

impl CanonicalState {
    /// Converts a 16-byte wire `InputPacket` directly into a raw `CanonicalState`
    /// (bits `0..16` match `CanonicalButton` 1:1).
    pub fn from_input_packet(pkt: InputPacket) -> Self {
        Self {
            buttons: pkt.buttons as u32,
            lx: pkt.lx,
            ly: pkt.ly,
            rx: pkt.rx,
            ry: pkt.ry,
            lt: pkt.l2,
            rt: pkt.r2,
            touchpad: None,
            imu: None,
            sequence: pkt.sequence,
        }
    }

    #[inline]
    pub fn is_pressed(&self, button: CanonicalButton) -> bool {
        (self.buttons & button.mask()) != 0
    }

    #[inline]
    pub fn set_button(&mut self, button: CanonicalButton, pressed: bool) {
        if pressed {
            self.buttons |= button.mask();
        } else {
            self.buttons &= !button.mask();
        }
    }
}
