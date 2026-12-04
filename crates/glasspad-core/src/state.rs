use std::collections::HashMap;
use serde::{Deserialize, Serialize};
use crate::protocol::InputPacket;

/// Digital button bitmasks matching `protocol/SPEC.md`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(u16)]
pub enum Button {
    DpadUp = 0x0001,
    DpadDown = 0x0002,
    DpadLeft = 0x0004,
    DpadRight = 0x0008,
    Start = 0x0010,
    Back = 0x0020,
    L3 = 0x0040,
    R3 = 0x0080,
    Lb = 0x0100,
    Rb = 0x0200,
    Guide = 0x0400,
    Touchpad = 0x0800,
    A = 0x1000,
    B = 0x2000,
    X = 0x4000,
    Y = 0x8000,
}

impl Button {
    pub const ALL: [Button; 16] = [
        Button::DpadUp,
        Button::DpadDown,
        Button::DpadLeft,
        Button::DpadRight,
        Button::Start,
        Button::Back,
        Button::L3,
        Button::R3,
        Button::Lb,
        Button::Rb,
        Button::Guide,
        Button::Touchpad,
        Button::A,
        Button::B,
        Button::X,
        Button::Y,
    ];

    pub fn mask(self) -> u16 {
        self as u16
    }
}

/// JSON-serializable button remapping & deadzone profile.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProfileMapping {
    pub name: String,
    pub deadzone: f32,
    #[serde(default)]
    pub button_remap: HashMap<Button, Button>,
}

impl Default for ProfileMapping {
    fn default() -> Self {
        Self {
            name: "Default".to_string(),
            deadzone: 0.08,
            button_remap: HashMap::new(),
        }
    }
}

impl ProfileMapping {
    pub fn from_json(json: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(json)
    }

    pub fn to_json(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string_pretty(self)
    }

    pub fn remap_buttons(&self, raw_buttons: u16) -> u16 {
        if self.button_remap.is_empty() {
            return raw_buttons;
        }
        let mut out = 0u16;
        for btn in Button::ALL {
            if (raw_buttons & btn.mask()) != 0 {
                let target = self.button_remap.get(&btn).copied().unwrap_or(btn);
                out |= target.mask();
            }
        }
        out
    }
}

/// Normalized/processed gamepad state ready for virtual controller injection or UI visualization.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct GamepadState {
    pub buttons: u16,
    pub lx: i16,
    pub ly: i16,
    pub rx: i16,
    pub ry: i16,
    pub l2: u8,
    pub r2: u8,
    pub sequence: u16,
}

impl GamepadState {
    pub fn from_packet(pkt: InputPacket, profile: &ProfileMapping) -> Self {
        let (lx, ly) = apply_radial_deadzone(pkt.lx, pkt.ly, profile.deadzone);
        let (rx, ry) = apply_radial_deadzone(pkt.rx, pkt.ry, profile.deadzone);
        let buttons = profile.remap_buttons(pkt.buttons);

        Self {
            buttons,
            lx,
            ly,
            rx,
            ry,
            l2: pkt.l2,
            r2: pkt.r2,
            sequence: pkt.sequence,
        }
    }

    pub fn is_pressed(&self, btn: Button) -> bool {
        (self.buttons & btn.mask()) != 0
    }
}

/// Applies a configurable radial inner deadzone (`0.0..1.0`) with smooth rescaling.
pub fn apply_radial_deadzone(x: i16, y: i16, deadzone: f32) -> (i16, i16) {
    let dz = deadzone.clamp(0.0, 0.95);
    let nx = (x as f32) / 32767.0;
    let ny = (y as f32) / 32767.0;
    let mag = (nx * nx + ny * ny).sqrt();

    if mag <= dz || mag == 0.0 {
        return (0, 0);
    }

    let scaled = ((mag - dz) / (1.0 - dz)).min(1.0);
    let factor = scaled / mag;
    let ox = (nx * factor * 32767.0).round().clamp(-32768.0, 32767.0) as i16;
    let oy = (ny * factor * 32767.0).round().clamp(-32768.0, 32767.0) as i16;
    (ox, oy)
}
