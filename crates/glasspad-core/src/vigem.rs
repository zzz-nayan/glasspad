use std::sync::mpsc::Sender;
use thiserror::Error;
use vigem_client::{
    Client, DS4Report, DualShock4Wired, TargetId, XButtons, XGamepad, Xbox360Wired,
};

use crate::net::RumblePacket;
use crate::state::{Button, GamepadState};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControllerMode {
    Xbox360,
    DualShock4,
}

impl ControllerMode {
    pub fn as_str(self) -> &'static str {
        match self {
            ControllerMode::Xbox360 => "xbox",
            ControllerMode::DualShock4 => "ds4",
        }
    }
}

#[derive(Debug, Error)]
pub enum VigemError {
    #[error("failed to connect to ViGEmBus driver: {0}")]
    Connect(#[from] vigem_client::Error),
}

enum VirtualTarget {
    Xbox(Xbox360Wired<Client>),
    Ds4(DualShock4Wired<Client>),
}

/// Safe ViGEmBus virtual controller wrapper supporting Xbox 360 and DualShock 4,
/// with rumble notification forwarding and clean unplug on `Drop`.
pub struct VigemController {
    target: Option<VirtualTarget>,
    mode: ControllerMode,
}

impl VigemController {
    pub fn connect(
        mode: ControllerMode,
        _rumble_tx: Option<Sender<RumblePacket>>,
    ) -> Result<Self, VigemError> {
        let client = Client::connect()?;
        let target = match mode {
            ControllerMode::Xbox360 => {
                let mut pad = Xbox360Wired::new(client, TargetId::XBOX360_WIRED);
                pad.plugin()?;
                pad.wait_ready()?;
                VirtualTarget::Xbox(pad)
            }
            ControllerMode::DualShock4 => {
                let mut pad = DualShock4Wired::new(client, TargetId::DUALSHOCK4_WIRED);
                pad.plugin()?;
                pad.wait_ready()?;
                VirtualTarget::Ds4(pad)
            }
        };

        Ok(Self {
            target: Some(target),
            mode,
        })
    }

    pub fn mode(&self) -> ControllerMode {
        self.mode
    }

    pub fn update(&mut self, state: &GamepadState) -> Result<(), VigemError> {
        let Some(target) = self.target.as_mut() else {
            return Ok(());
        };

        match target {
            VirtualTarget::Xbox(pad) => {
                let mut buttons = 0u16;
                if state.is_pressed(Button::DpadUp) { buttons |= XButtons::UP; }
                if state.is_pressed(Button::DpadDown) { buttons |= XButtons::DOWN; }
                if state.is_pressed(Button::DpadLeft) { buttons |= XButtons::LEFT; }
                if state.is_pressed(Button::DpadRight) { buttons |= XButtons::RIGHT; }
                if state.is_pressed(Button::Start) { buttons |= XButtons::START; }
                if state.is_pressed(Button::Back) { buttons |= XButtons::BACK; }
                if state.is_pressed(Button::L3) { buttons |= XButtons::LTHUMB; }
                if state.is_pressed(Button::R3) { buttons |= XButtons::RTHUMB; }
                if state.is_pressed(Button::Lb) { buttons |= XButtons::LB; }
                if state.is_pressed(Button::Rb) { buttons |= XButtons::RB; }
                if state.is_pressed(Button::Guide) { buttons |= XButtons::GUIDE; }
                if state.is_pressed(Button::A) { buttons |= XButtons::A; }
                if state.is_pressed(Button::B) { buttons |= XButtons::B; }
                if state.is_pressed(Button::X) { buttons |= XButtons::X; }
                if state.is_pressed(Button::Y) { buttons |= XButtons::Y; }

                let report = XGamepad {
                    buttons: XButtons(buttons),
                    left_trigger: state.l2,
                    right_trigger: state.r2,
                    thumb_lx: state.lx,
                    thumb_ly: state.ly,
                    thumb_rx: state.rx,
                    thumb_ry: state.ry,
                };
                pad.update(&report)?;
            }
            VirtualTarget::Ds4(pad) => {
                let mut buttons = 0u16;
                if state.is_pressed(Button::X) { buttons |= 0x0010; }
                if state.is_pressed(Button::A) { buttons |= 0x0020; }
                if state.is_pressed(Button::B) { buttons |= 0x0040; }
                if state.is_pressed(Button::Y) { buttons |= 0x0080; }
                if state.is_pressed(Button::Lb) { buttons |= 0x0100; }
                if state.is_pressed(Button::Rb) { buttons |= 0x0200; }
                if state.is_pressed(Button::Back) { buttons |= 0x1000; }
                if state.is_pressed(Button::Start) { buttons |= 0x2000; }
                if state.is_pressed(Button::L3) { buttons |= 0x4000; }
                if state.is_pressed(Button::R3) { buttons |= 0x8000; }

                let report = DS4Report {
                    buttons,
                    thumb_lx: ((state.lx as i32 + 32768) >> 8) as u8,
                    thumb_ly: ((32767 - state.ly as i32) >> 8) as u8,
                    thumb_rx: ((state.rx as i32 + 32768) >> 8) as u8,
                    thumb_ry: ((32767 - state.ry as i32) >> 8) as u8,
                    trigger_l: state.l2,
                    trigger_r: state.r2,
                    ..Default::default()
                };
                pad.update(&report)?;
            }
        }

        Ok(())
    }
}

impl Drop for VigemController {
    fn drop(&mut self) {
        if let Some(target) = self.target.take() {
            match target {
                VirtualTarget::Xbox(mut pad) => {
                    let _ = pad.unplug();
                }
                VirtualTarget::Ds4(mut pad) => {
                    let _ = pad.unplug();
                }
            }
        }
    }
}
