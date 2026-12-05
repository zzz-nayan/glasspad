use std::collections::HashMap;
use serde::{Deserialize, Serialize};
use crate::input::{CanonicalButton, CanonicalState};

pub const PROFILE_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum ResponseCurve {
    Linear,
    Quadratic,
    Cubic,
    CustomExponent(f32),
}

impl Default for ResponseCurve {
    fn default() -> Self {
        Self::Linear
    }
}

impl ResponseCurve {
    pub fn apply(self, magnitude: f32) -> f32 {
        let m = magnitude.clamp(0.0, 1.0);
        match self {
            ResponseCurve::Linear => m,
            ResponseCurve::Quadratic => m * m,
            ResponseCurve::Cubic => m * m * m,
            ResponseCurve::CustomExponent(exp) => m.powf(exp.clamp(0.2, 5.0)),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct StickConfig {
    pub inner_deadzone: f32,
    pub outer_deadzone: f32,
    pub curve: ResponseCurve,
    pub invert_x: bool,
    pub invert_y: bool,
}

impl Default for StickConfig {
    fn default() -> Self {
        Self {
            inner_deadzone: 0.08,
            outer_deadzone: 0.02,
            curve: ResponseCurve::Linear,
            invert_x: false,
            invert_y: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TriggerConfig {
    pub deadzone: u8,
    pub hair_trigger_threshold: Option<u8>,
}

impl Default for TriggerConfig {
    fn default() -> Self {
        Self {
            deadzone: 4,
            hair_trigger_threshold: None,
        }
    }
}

/// Maps a two-button chord (`modifier + trigger`) to an output button,
/// suppressing `trigger` while `modifier` is active.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChordMapping {
    pub modifier: CanonicalButton,
    pub trigger: CanonicalButton,
    pub output: CanonicalButton,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GyroAimMode {
    Off,
    RightStick,
    Mouse,
}

impl Default for GyroAimMode {
    fn default() -> Self {
        Self::Off
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GyroActivation {
    Always,
    LeftTrigger,
    LeftBumper,
}

impl Default for GyroActivation {
    fn default() -> Self {
        Self::Always
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct GyroConfig {
    #[serde(default)]
    pub mode: GyroAimMode,
    #[serde(default)]
    pub activation: GyroActivation,
    #[serde(default = "default_gyro_sens")]
    pub sensitivity: f32,
    #[serde(default = "default_gyro_deadzone")]
    pub deadzone: i16,
    #[serde(default)]
    pub invert_x: bool,
    #[serde(default)]
    pub invert_y: bool,
}

fn default_gyro_sens() -> f32 {
    1.0
}

fn default_gyro_deadzone() -> i16 {
    60
}

impl Default for GyroConfig {
    fn default() -> Self {
        Self {
            mode: GyroAimMode::Off,
            activation: GyroActivation::Always,
            sensitivity: default_gyro_sens(),
            deadzone: default_gyro_deadzone(),
            invert_x: false,
            invert_y: false,
        }
    }
}

pub fn default_paddle_bindings() -> [CanonicalButton; 4] {
    [
        CanonicalButton::South,
        CanonicalButton::East,
        CanonicalButton::L3,
        CanonicalButton::R3,
    ]
}

/// JSON-serializable controller mapping, deadzone, curve, gyro, paddle, and chord profile.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MappingProfile {
    pub schema_version: u32,
    pub name: String,
    #[serde(default)]
    pub left_stick: StickConfig,
    #[serde(default)]
    pub right_stick: StickConfig,
    #[serde(default)]
    pub left_trigger: TriggerConfig,
    #[serde(default)]
    pub right_trigger: TriggerConfig,
    #[serde(default)]
    pub gyro: GyroConfig,
    #[serde(default = "default_paddle_bindings")]
    pub paddle_bindings: [CanonicalButton; 4],
    #[serde(default)]
    pub button_map: HashMap<CanonicalButton, CanonicalButton>,
    #[serde(default)]
    pub chords: Vec<ChordMapping>,
}

impl Default for MappingProfile {
    fn default() -> Self {
        Self {
            schema_version: PROFILE_SCHEMA_VERSION,
            name: "Default".to_string(),
            left_stick: StickConfig::default(),
            right_stick: StickConfig::default(),
            left_trigger: TriggerConfig::default(),
            right_trigger: TriggerConfig::default(),
            gyro: GyroConfig::default(),
            paddle_bindings: default_paddle_bindings(),
            button_map: HashMap::new(),
            chords: Vec::new(),
        }
    }
}

impl MappingProfile {
    pub fn with_deadzone(deadzone: f32) -> Self {
        let mut profile = Self::default();
        profile.left_stick.inner_deadzone = deadzone;
        profile.right_stick.inner_deadzone = deadzone;
        profile
    }

    /// Nintendo-style face layout swap (`South <-> East`, `West <-> North`).
    pub fn nintendo_swap() -> Self {
        let mut button_map = HashMap::new();
        button_map.insert(CanonicalButton::South, CanonicalButton::East);
        button_map.insert(CanonicalButton::East, CanonicalButton::South);
        button_map.insert(CanonicalButton::West, CanonicalButton::North);
        button_map.insert(CanonicalButton::North, CanonicalButton::West);
        Self {
            name: "Switch Layout".to_string(),
            button_map,
            ..Default::default()
        }
    }

    /// Tighter deadzones + quadratic aim curve + hair triggers for shooters.
    pub fn fps_tight() -> Self {
        let mut p = Self::default();
        p.name = "FPS Tight".to_string();
        p.left_stick.inner_deadzone = 0.05;
        p.right_stick.inner_deadzone = 0.04;
        p.right_stick.curve = ResponseCurve::Quadratic;
        p.left_trigger.hair_trigger_threshold = Some(40);
        p.right_trigger.hair_trigger_threshold = Some(40);
        p
    }

    pub fn from_json(json: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(json)
    }

    pub fn to_json(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string_pretty(self)
    }

    /// Transforms raw `CanonicalState` through stick shaping, trigger shaping,
    /// gyro-to-stick injection, button/paddle remaps, and chord layers.
    pub fn apply(&self, raw: CanonicalState) -> CanonicalState {
        let (lx, ly) = shape_stick(raw.lx, raw.ly, &self.left_stick);
        let (mut rx, mut ry) = shape_stick(raw.rx, raw.ry, &self.right_stick);
        let lt = shape_trigger(raw.lt, &self.left_trigger);
        let rt = shape_trigger(raw.rt, &self.right_trigger);
        let buttons = self.map_buttons(raw.buttons);

        if self.gyro.mode == GyroAimMode::RightStick {
            if let Some((gx, gy)) = compute_gyro_rate(&raw, &self.gyro) {
                let scale = 14.0 * self.gyro.sensitivity.clamp(0.1, 6.0);
                let add_x = (gx * scale).round() as i32;
                let add_y = (gy * scale).round() as i32;
                rx = (rx as i32 + add_x).clamp(-32768, 32767) as i16;
                ry = (ry as i32 + add_y).clamp(-32768, 32767) as i16;
            }
        }

        CanonicalState {
            buttons,
            lx,
            ly,
            rx,
            ry,
            lt,
            rt,
            touchpad: raw.touchpad,
            imu: raw.imu,
            sequence: raw.sequence,
        }
    }

    fn map_buttons(&self, raw_buttons: u32) -> u32 {
        let mut suppressed_mask = 0u32;
        let mut chord_outputs = 0u32;

        for chord in &self.chords {
            let has_mod = (raw_buttons & chord.modifier.mask()) != 0;
            let has_trig = (raw_buttons & chord.trigger.mask()) != 0;
            if has_mod && has_trig {
                suppressed_mask |= chord.modifier.mask() | chord.trigger.mask();
                chord_outputs |= chord.output.mask();
            }
        }

        let remaining = raw_buttons & !suppressed_mask;
        let paddles = [
            CanonicalButton::Paddle1,
            CanonicalButton::Paddle2,
            CanonicalButton::Paddle3,
            CanonicalButton::Paddle4,
        ];
        let mut out = 0u32;
        for btn in CanonicalButton::ALL {
            if (remaining & btn.mask()) != 0 {
                let target = if let Some(&explicit) = self.button_map.get(&btn) {
                    explicit
                } else if let Some(idx) = paddles.iter().position(|&p| p == btn) {
                    self.paddle_bindings[idx]
                } else {
                    btn
                };
                out |= target.mask();
            }
        }

        out | chord_outputs
    }
}

/// Computes normalized angular velocity `(yaw_x, pitch_y)` in DS4 gyro LSB units after
/// activation gating, deadzone, and axis inversion (`None` if gated off or no IMU sample).
pub fn compute_gyro_rate(raw: &CanonicalState, cfg: &GyroConfig) -> Option<(f32, f32)> {
    if cfg.mode == GyroAimMode::Off {
        return None;
    }
    let imu = raw.imu?;
    let active = match cfg.activation {
        GyroActivation::Always => true,
        GyroActivation::LeftTrigger => raw.lt >= 40,
        GyroActivation::LeftBumper => raw.is_pressed(CanonicalButton::L1),
    };
    if !active {
        return None;
    }

    let dz = cfg.deadzone.max(0) as f32;
    let apply_dz = |v: i16| -> f32 {
        let f = v as f32;
        let mag = f.abs();
        if mag <= dz {
            0.0
        } else {
            f.signum() * (mag - dz)
        }
    };

    let mut dx = apply_dz(imu.gyro_y);
    let mut dy = apply_dz(imu.gyro_x);
    if cfg.invert_x {
        dx = -dx;
    }
    if cfg.invert_y {
        dy = -dy;
    }
    if dx == 0.0 && dy == 0.0 {
        None
    } else {
        Some((dx, dy))
    }
}

/// Shapes a 2-axis thumbstick using radial inner/outer deadzones, response curve, and inversions.
pub fn shape_stick(x: i16, y: i16, cfg: &StickConfig) -> (i16, i16) {
    let inner = cfg.inner_deadzone.clamp(0.0, 0.90);
    let outer = cfg.outer_deadzone.clamp(0.0, 0.45);
    let max_active = (1.0 - outer).max(inner + 0.05);

    let mut nx = (x as f32) / 32767.0;
    let mut ny = (y as f32) / 32767.0;
    if cfg.invert_x {
        nx = -nx;
    }
    if cfg.invert_y {
        ny = -ny;
    }

    let mag = (nx * nx + ny * ny).sqrt();
    if mag <= inner || mag == 0.0 {
        return (0, 0);
    }

    let normalized = ((mag - inner) / (max_active - inner)).clamp(0.0, 1.0);
    let curved = cfg.curve.apply(normalized);
    let factor = curved / mag;

    let ox = (nx * factor * 32767.0).round().clamp(-32768.0, 32767.0) as i16;
    let oy = (ny * factor * 32767.0).round().clamp(-32768.0, 32767.0) as i16;
    (ox, oy)
}

pub fn shape_trigger(raw: u8, cfg: &TriggerConfig) -> u8 {
    if raw <= cfg.deadzone {
        return 0;
    }
    if let Some(hair) = cfg.hair_trigger_threshold {
        if raw >= hair {
            return 255;
        }
    }
    let span = (255 - cfg.deadzone).max(1) as f32;
    let scaled = ((raw - cfg.deadzone) as f32 / span) * 255.0;
    scaled.round().clamp(0.0, 255.0) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nintendo_swap_remaps_face_buttons() {
        let profile = MappingProfile::nintendo_swap();
        let raw = CanonicalState {
            buttons: CanonicalButton::South.mask() | CanonicalButton::West.mask(),
            ..Default::default()
        };
        let mapped = profile.apply(raw);
        assert!(mapped.is_pressed(CanonicalButton::East));
        assert!(mapped.is_pressed(CanonicalButton::North));
        assert!(!mapped.is_pressed(CanonicalButton::South));
        assert!(!mapped.is_pressed(CanonicalButton::West));
    }

    #[test]
    fn chord_mapping_consumes_modifier_and_trigger() {
        let mut profile = MappingProfile::default();
        profile.chords.push(ChordMapping {
            modifier: CanonicalButton::Select,
            trigger: CanonicalButton::Start,
            output: CanonicalButton::Guide,
        });
        let raw = CanonicalState {
            buttons: CanonicalButton::Select.mask() | CanonicalButton::Start.mask(),
            ..Default::default()
        };
        let mapped = profile.apply(raw);
        assert!(mapped.is_pressed(CanonicalButton::Guide));
        assert!(!mapped.is_pressed(CanonicalButton::Select));
        assert!(!mapped.is_pressed(CanonicalButton::Start));
    }

    #[test]
    fn stick_deadzone_and_curve_and_json_roundtrip() {
        let mut profile = MappingProfile::fps_tight();
        profile.left_stick.invert_y = true;
        let json = profile.to_json().expect("serialize");
        let loaded = MappingProfile::from_json(&json).expect("deserialize");
        assert_eq!(loaded, profile);

        let (dx, dy) = shape_stick(500, 500, &loaded.left_stick);
        assert_eq!((dx, dy), (0, 0));

        let (fx, fy) = shape_stick(0, 32767, &loaded.left_stick);
        assert_eq!(fx, 0);
        assert_eq!(fy, -32767);
    }

    #[test]
    fn hair_trigger_snaps_to_full() {
        let cfg = TriggerConfig {
            deadzone: 10,
            hair_trigger_threshold: Some(50),
        };
        assert_eq!(shape_trigger(10, &cfg), 0);
        assert_eq!(shape_trigger(50, &cfg), 255);
    }

    #[test]
    fn gyro_right_stick_and_paddle_bindings_map_cleanly() {
        let mut profile = MappingProfile::default();
        profile.gyro.mode = GyroAimMode::RightStick;
        profile.gyro.activation = GyroActivation::LeftTrigger;
        profile.gyro.sensitivity = 1.5;

        let mut raw = CanonicalState {
            buttons: CanonicalButton::Paddle1.mask() | CanonicalButton::Paddle3.mask(),
            lt: 0,
            imu: Some(crate::input::ImuSample {
                gyro_x: 400,
                gyro_y: -500,
                ..Default::default()
            }),
            ..Default::default()
        };

        // Trigger not pulled yet: paddles map, gyro gated off
        let gated = profile.apply(raw);
        assert!(gated.is_pressed(CanonicalButton::South));
        assert!(gated.is_pressed(CanonicalButton::L3));
        assert_eq!((gated.rx, gated.ry), (0, 0));

        // Pull LT -> gyro injects onto right stick
        raw.lt = 120;
        let aimed = profile.apply(raw);
        assert!(aimed.rx < 0);
        assert!(aimed.ry > 0);
    }
}
