use std::path::PathBuf;
use clap::{Args, Parser, Subcommand, ValueEnum};
use glasspad_core::{MappingProfile, SecurityMode, TargetKind};

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum CliMode {
    Xbox,
    XboxSeries,
    Ds4,
    Dualsense,
    SwitchPro,
}

impl From<CliMode> for TargetKind {
    fn from(value: CliMode) -> Self {
        match value {
            CliMode::Xbox => TargetKind::Xbox360,
            CliMode::XboxSeries => TargetKind::XboxSeries,
            CliMode::Ds4 => TargetKind::DualShock4,
            CliMode::Dualsense => TargetKind::DualSense,
            CliMode::SwitchPro => TargetKind::SwitchPro,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum CliSecurityMode {
    Free,
    Encrypted,
}

impl From<CliSecurityMode> for SecurityMode {
    fn from(value: CliSecurityMode) -> Self {
        match value {
            CliSecurityMode::Free => SecurityMode::Free,
            CliSecurityMode::Encrypted => SecurityMode::Encrypted,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum PresetKind {
    Default,
    NintendoSwap,
    FpsTight,
}

impl PresetKind {
    pub fn build(self) -> MappingProfile {
        match self {
            PresetKind::Default => MappingProfile::default(),
            PresetKind::NintendoSwap => MappingProfile::nintendo_swap(),
            PresetKind::FpsTight => MappingProfile::fps_tight(),
        }
    }
}

#[derive(Debug, Parser)]
#[command(
    name = "glasspad",
    version,
    about = "Glasspad virtual gamepad receiver & diagnostics CLI",
    args_conflicts_with_subcommands = true
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Option<Commands>,

    #[command(flatten)]
    pub run_args: RunArgs,
}

#[derive(Debug, Subcommand)]
pub enum Commands {
    /// Start the virtual controller receiver
    Run(RunArgs),
    /// Diagnose LAN IP, ports, ViGEmBus driver, and ADB connectivity
    Doctor(PortArgs),
    /// Inspect live incoming controller packets without ViGEmBus
    Monitor(MonitorArgs),
    /// Manage USB adb reverse port forwarding
    Adb {
        #[command(subcommand)]
        action: AdbAction,
    },
    /// Create, validate, and inspect JSON mapping profiles
    Profile {
        #[command(subcommand)]
        action: ProfileAction,
    },
    /// List supported and planned virtual controller targets
    Targets,
    /// Send a test haptic rumble pulse to the connected phone
    RumbleTest(RumbleTestArgs),
    /// Manage security mode (free/encrypted) and trusted devices
    Trust {
        #[command(subcommand)]
        action: TrustAction,
    },
}

#[derive(Debug, Clone, Args)]
pub struct RunArgs {
    /// UDP & TCP listen port
    #[arg(long, default_value_t = 5555)]
    pub port: u16,

    /// Virtual controller target mode
    #[arg(long, value_enum, default_value_t = CliMode::XboxSeries)]
    pub mode: CliMode,

    /// Load a custom JSON MappingProfile file
    #[arg(long)]
    pub profile: Option<PathBuf>,

    /// Built-in mapping preset (ignored if --profile is given)
    #[arg(long, value_enum, default_value_t = PresetKind::Default)]
    pub preset: PresetKind,

    /// Override radial inner deadzone (0.0..0.90)
    #[arg(long)]
    pub deadzone: Option<f32>,

    /// Gyro aiming output mode (`off`, `stick`, or `mouse`)
    #[arg(long, value_enum)]
    pub gyro_aim: Option<CliGyroAimMode>,

    /// Gyro aiming sensitivity multiplier (0.2..=4.0)
    #[arg(long)]
    pub gyro_sens: Option<f32>,

    /// When gyro aiming is active (`always`, `lt`, or `lb`)
    #[arg(long, value_enum)]
    pub gyro_activation: Option<CliGyroActivation>,

    /// Automatically run `adb reverse tcp:<port> tcp:<port>` and remove on exit
    #[arg(long, default_value_t = false)]
    pub adb: bool,

    /// Run with an in-memory MockBackend instead of ViGEmBus
    #[arg(long, default_value_t = false)]
    pub dry_run: bool,

    /// Stream live snapshots as newline-delimited JSON
    #[arg(long, default_value_t = false)]
    pub json: bool,

    /// Security mode (`free` or `encrypted`). Defaults to saved setting
    #[arg(long, value_enum)]
    pub security: Option<CliSecurityMode>,

    /// Shorthand for `--security encrypted`
    #[arg(long, default_value_t = false)]
    pub encrypted: bool,

    /// Hide terminal QR code printout in encrypted mode
    #[arg(long, default_value_t = false)]
    pub no_qr: bool,
}

#[derive(Debug, Clone, Args)]
pub struct PortArgs {
    /// UDP & TCP port to check
    #[arg(long, default_value_t = 5555)]
    pub port: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum MonitorLayout {
    Auto,
    Ps,
    Xbox,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum CliGyroAimMode {
    Off,
    Stick,
    Mouse,
}

impl From<CliGyroAimMode> for glasspad_core::GyroAimMode {
    fn from(value: CliGyroAimMode) -> Self {
        match value {
            CliGyroAimMode::Off => Self::Off,
            CliGyroAimMode::Stick => Self::RightStick,
            CliGyroAimMode::Mouse => Self::Mouse,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum CliGyroActivation {
    Always,
    Lt,
    Lb,
}

impl From<CliGyroActivation> for glasspad_core::GyroActivation {
    fn from(value: CliGyroActivation) -> Self {
        match value {
            CliGyroActivation::Always => Self::Always,
            CliGyroActivation::Lt => Self::LeftTrigger,
            CliGyroActivation::Lb => Self::LeftBumper,
        }
    }
}

#[derive(Debug, Clone, Args)]
pub struct MonitorArgs {
    /// UDP & TCP listen port
    #[arg(long, default_value_t = 5555)]
    pub port: u16,

    /// Optional JSON MappingProfile to apply during monitoring
    #[arg(long)]
    pub profile: Option<PathBuf>,

    /// Show raw unmapped input (disables default deadzone)
    #[arg(long, default_value_t = false)]
    pub raw: bool,

    /// Controller layout to draw (`auto`, `ps`, or `xbox`)
    #[arg(long, value_enum, default_value_t = MonitorLayout::Auto)]
    pub layout: MonitorLayout,

    /// Gyro aiming output mode (`off`, `stick`, or `mouse`)
    #[arg(long, value_enum)]
    pub gyro_aim: Option<CliGyroAimMode>,

    /// Gyro aiming sensitivity multiplier (0.2..=4.0)
    #[arg(long)]
    pub gyro_sens: Option<f32>,

    /// When gyro aiming is active (`always`, `lt`, or `lb`)
    #[arg(long, value_enum)]
    pub gyro_activation: Option<CliGyroActivation>,

    /// Security mode (`free` or `encrypted`). Defaults to saved setting
    #[arg(long, value_enum)]
    pub security: Option<CliSecurityMode>,

    /// Shorthand for `--security encrypted`
    #[arg(long, default_value_t = false)]
    pub encrypted: bool,
}

#[derive(Debug, Subcommand)]
pub enum AdbAction {
    /// Show connected ADB devices and active reverse rules
    Status,
    /// Forward phone localhost port to PC via `adb reverse`
    Forward(PortArgs),
    /// Remove `adb reverse` rule for the specified port
    Clear(PortArgs),
}

#[derive(Debug, Subcommand)]
pub enum ProfileAction {
    /// Write a starter JSON mapping profile to disk
    Init {
        /// Output JSON file path
        path: PathBuf,
        /// Preset to initialize from
        #[arg(long, value_enum, default_value_t = PresetKind::Default)]
        preset: PresetKind,
    },
    /// Validate and summarize a JSON mapping profile file
    Validate {
        /// Profile JSON file path
        path: PathBuf,
    },
    /// List available built-in presets
    Presets,
}

#[derive(Debug, Clone, Args)]
pub struct RumbleTestArgs {
    /// UDP & TCP listen port
    #[arg(long, default_value_t = 5555)]
    pub port: u16,

    /// Low-frequency (large) motor intensity (0..=255)
    #[arg(long, default_value_t = 200)]
    pub large: u8,

    /// High-frequency (small) motor intensity (0..=255)
    #[arg(long, default_value_t = 120)]
    pub small: u8,

    /// Pulse duration in milliseconds
    #[arg(long, default_value_t = 350)]
    pub duration_ms: u64,
}

#[derive(Debug, Subcommand)]
pub enum TrustAction {
    /// List current security mode and all saved trusted devices
    List,
    /// Set persisted security mode (`free` or `encrypted`)
    Mode {
        #[arg(value_enum)]
        mode: CliSecurityMode,
    },
    /// Enable an existing trusted device
    Enable { device_id: String },
    /// Temporarily disable a trusted device without revoking its key
    Disable { device_id: String },
    /// Update trust duration (`always`, `20h`, `3d`, etc.) for an existing trusted device
    Allow {
        device_id: String,
        #[arg(long)]
        duration: String,
    },
    /// Permanently remove a trusted device
    Revoke { device_id: String },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bare_invocation_defaults_to_run_args() {
        let cli = Cli::try_parse_from(["glasspad", "--mode", "ds4", "--port", "6000", "--dry-run"])
            .expect("parse bare args");
        assert!(cli.command.is_none());
        assert_eq!(cli.run_args.mode, CliMode::Ds4);
        assert_eq!(cli.run_args.port, 6000);
        assert!(cli.run_args.dry_run);
    }

    #[test]
    fn subcommands_parse_cleanly() {
        assert!(Cli::try_parse_from(["glasspad", "doctor"]).is_ok());
        assert!(Cli::try_parse_from(["glasspad", "targets"]).is_ok());
        assert!(Cli::try_parse_from(["glasspad", "adb", "forward", "--port", "5555"]).is_ok());
        assert!(Cli::try_parse_from(["glasspad", "profile", "presets"]).is_ok());
        assert!(Cli::try_parse_from(["glasspad", "monitor", "--raw"]).is_ok());
        assert!(Cli::try_parse_from(["glasspad", "monitor", "--layout", "ps"]).is_ok());
        assert!(Cli::try_parse_from(["glasspad", "monitor", "--layout", "xbox"]).is_ok());
        assert!(Cli::try_parse_from([
            "glasspad",
            "--gyro-aim",
            "stick",
            "--gyro-sens",
            "1.5",
            "--gyro-activation",
            "lt",
            "--dry-run"
        ])
        .is_ok());
        assert!(Cli::try_parse_from(["glasspad", "rumble-test", "--large", "255"]).is_ok());
        assert!(Cli::try_parse_from(["glasspad", "--encrypted", "--dry-run"]).is_ok());
        assert!(Cli::try_parse_from(["glasspad", "trust", "list"]).is_ok());
        assert!(Cli::try_parse_from(["glasspad", "trust", "mode", "encrypted"]).is_ok());
        assert!(
            Cli::try_parse_from(["glasspad", "trust", "allow", "dev1", "--duration", "3d"]).is_ok()
        );
    }
}
