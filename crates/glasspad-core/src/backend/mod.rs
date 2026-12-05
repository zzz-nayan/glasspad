pub mod mock;
pub mod vigem;

use std::sync::mpsc::Sender;
use thiserror::Error;
use crate::input::CanonicalState;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TargetKind {
    Xbox360,
    XboxSeries,
    DualShock4,
    DualSense,
    SwitchPro,
}

impl TargetKind {
    pub const ALL: [TargetKind; 5] = [
        TargetKind::Xbox360,
        TargetKind::XboxSeries,
        TargetKind::DualShock4,
        TargetKind::DualSense,
        TargetKind::SwitchPro,
    ];

    pub fn is_supported_now(self) -> bool {
        matches!(
            self,
            TargetKind::Xbox360 | TargetKind::XboxSeries | TargetKind::DualShock4
        )
    }

    pub fn wire_hint(self) -> u8 {
        match self {
            TargetKind::Xbox360 | TargetKind::XboxSeries => 1,
            TargetKind::DualShock4 => 2,
            TargetKind::SwitchPro => 3,
            TargetKind::DualSense => 4,
        }
    }

    pub fn from_wire_hint(hint: u8) -> Option<Self> {
        match hint {
            1 => Some(TargetKind::XboxSeries),
            2 => Some(TargetKind::DualShock4),
            3 => Some(TargetKind::SwitchPro),
            4 => Some(TargetKind::DualSense),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            TargetKind::Xbox360 => "xbox360",
            TargetKind::XboxSeries => "xbox-series",
            TargetKind::DualShock4 => "ds4",
            TargetKind::DualSense => "dualsense",
            TargetKind::SwitchPro => "switch-pro",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            TargetKind::Xbox360 => "Xbox 360",
            TargetKind::XboxSeries => "Xbox Series X|S",
            TargetKind::DualShock4 => "DualShock 4",
            TargetKind::DualSense => "DualSense (PS5)",
            TargetKind::SwitchPro => "Switch Pro",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BackendCapabilities {
    pub target: TargetKind,
    pub supports_rumble: bool,
    pub supports_analog_triggers: bool,
    pub supports_imu: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FeedbackEvent {
    Rumble { large_motor: u8, small_motor: u8 },
    Led { player_index: u8 },
    Lightbar { r: u8, g: u8, b: u8 },
}

#[derive(Debug, Error)]
pub enum BackendError {
    #[error("virtual controller driver error: {0}")]
    Driver(String),
    #[error("target {0:?} requires a future HID driver not yet implemented")]
    UnsupportedTarget(TargetKind),
}

pub trait ControllerBackend: Send {
    fn capabilities(&self) -> BackendCapabilities;
    fn submit(&mut self, state: &CanonicalState) -> Result<(), BackendError>;
    fn unplug(&mut self) -> Result<(), BackendError>;
}

/// Instantiates a virtual controller backend for the requested target.
pub fn create_backend(
    target: TargetKind,
    feedback_tx: Option<Sender<FeedbackEvent>>,
) -> Result<Box<dyn ControllerBackend>, BackendError> {
    match target {
        TargetKind::Xbox360 | TargetKind::XboxSeries | TargetKind::DualShock4 => {
            let backend = vigem::VigemBackend::connect(target, feedback_tx)?;
            Ok(Box::new(backend))
        }
        TargetKind::DualSense | TargetKind::SwitchPro => Err(BackendError::UnsupportedTarget(target)),
    }
}
