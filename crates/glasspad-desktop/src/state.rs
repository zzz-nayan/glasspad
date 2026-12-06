use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, Mutex};

use glasspad_core::backend::mock::MockBackend;
use glasspad_core::backend::vigem::VigemBackend;
use glasspad_core::{
    create_backend, detect_lan_ipv4, parse_duration_str, BackendFactory, CanonicalButton,
    CanonicalState, CoreEngine, FeedbackEvent, GyroActivation, GyroAimMode, MappingProfile,
    NetConfig, NetHandle, SecurityMode, SecuritySnapshot, TargetKind, TargetPolicy,
    TrustDuration, TrustStore,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PersistedSettings {
    port: u16,
    force_xbox: bool,
    #[serde(default = "default_target_mode")]
    target_mode: String,
    preset: String,
    deadzone: f32,
    #[serde(default = "default_gyro_mode")]
    gyro_mode: String,
    #[serde(default = "default_gyro_activation")]
    gyro_activation: String,
    #[serde(default = "default_gyro_sensitivity")]
    gyro_sensitivity: f32,
    #[serde(default)]
    gyro_invert_x: bool,
    #[serde(default)]
    gyro_invert_y: bool,
    #[serde(default = "default_paddle_bindings")]
    paddle_bindings: [String; 4],
}

fn default_target_mode() -> String {
    "auto".to_string()
}

fn default_gyro_mode() -> String {
    "off".to_string()
}

fn default_gyro_activation() -> String {
    "always".to_string()
}

fn default_gyro_sensitivity() -> f32 {
    1.0
}

fn default_paddle_bindings() -> [String; 4] {
    [
        "south".to_string(),
        "east".to_string(),
        "l3".to_string(),
        "r3".to_string(),
    ]
}

impl Default for PersistedSettings {
    fn default() -> Self {
        Self {
            port: 5555,
            force_xbox: false,
            target_mode: default_target_mode(),
            preset: "default".to_string(),
            deadzone: 0.08,
            gyro_mode: default_gyro_mode(),
            gyro_activation: default_gyro_activation(),
            gyro_sensitivity: default_gyro_sensitivity(),
            gyro_invert_x: false,
            gyro_invert_y: false,
            paddle_bindings: default_paddle_bindings(),
        }
    }
}

fn settings_path() -> Option<PathBuf> {
    std::env::var_os("APPDATA")
        .or_else(|| std::env::var_os("HOME"))
        .map(|base| PathBuf::from(base).join("Glasspad").join("settings.json"))
}

fn load_settings() -> PersistedSettings {
    let Some(path) = settings_path() else {
        return PersistedSettings::default();
    };
    fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_settings(inner: &DesktopInner) {
    let Some(path) = settings_path() else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let payload = PersistedSettings {
        port: inner.port,
        force_xbox: inner.force_xbox,
        target_mode: inner.target_mode.clone(),
        preset: inner.preset.clone(),
        deadzone: inner.deadzone,
        gyro_mode: inner.gyro_mode.clone(),
        gyro_activation: inner.gyro_activation.clone(),
        gyro_sensitivity: inner.gyro_sensitivity,
        gyro_invert_x: inner.gyro_invert_x,
        gyro_invert_y: inner.gyro_invert_y,
        paddle_bindings: inner.paddle_bindings.clone(),
    };
    if let Ok(json) = serde_json::to_string_pretty(&payload) {
        let _ = fs::write(path, json);
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct DebugOverrides {
    pub simulate_connected: bool,
    pub anonymize_names: bool,
    pub custom_device_name: String,
    pub demo_inputs: bool,
    pub preview_layout: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct StatusPayload {
    pub debug_build: bool,
    pub debug_overrides: DebugOverrides,
    pub lan_ip: String,
    pub port: u16,
    pub active_target: String,
    pub phone_layout: Option<String>,
    pub force_xbox: bool,
    pub target_mode: String,
    pub preset: String,
    pub deadzone: f32,
    pub gyro_mode: String,
    pub gyro_activation: String,
    pub gyro_sensitivity: f32,
    pub gyro_invert_x: bool,
    pub gyro_invert_y: bool,
    pub paddle_bindings: [String; 4],
    pub lightbar: Option<[u8; 3]>,
    pub connected: bool,
    pub client_addr: Option<String>,
    pub packet_rate_hz: u64,
    pub dropped_packets: u64,
    pub vigem_ready: bool,
    pub dry_run: bool,
    pub adb_active: bool,
    pub last_error: Option<String>,
    pub state: CanonicalState,
    pub security: SecuritySnapshot,
}

pub struct DesktopState {
    inner: Mutex<DesktopInner>,
}

struct DesktopInner {
    port: u16,
    force_xbox: bool,
    target_mode: String,
    preset: String,
    deadzone: f32,
    gyro_mode: String,
    gyro_activation: String,
    gyro_sensitivity: f32,
    gyro_invert_x: bool,
    gyro_invert_y: bool,
    paddle_bindings: [String; 4],
    #[cfg(debug_assertions)]
    debug_overrides: DebugOverrides,
    vigem_ready: bool,
    dry_run: bool,
    adb_active: bool,
    last_error: Option<String>,
    engine: Option<CoreEngine>,
}

impl DesktopState {
    pub fn new() -> Self {
        let saved = load_settings();
        let target_mode = if saved.force_xbox {
            "xbox".to_string()
        } else if matches!(saved.target_mode.as_str(), "auto" | "ds4" | "xbox") {
            saved.target_mode
        } else {
            "auto".to_string()
        };
        let gyro_mode = if parse_gyro_mode(&saved.gyro_mode).is_ok() {
            saved.gyro_mode.trim().to_ascii_lowercase()
        } else {
            default_gyro_mode()
        };
        let gyro_activation = if parse_gyro_activation(&saved.gyro_activation).is_ok() {
            saved.gyro_activation.trim().to_ascii_lowercase()
        } else {
            default_gyro_activation()
        };
        let paddle_bindings = std::array::from_fn(|i| {
            let candidate = &saved.paddle_bindings[i];
            if parse_paddle_button(candidate).is_ok() {
                candidate.trim().to_ascii_lowercase()
            } else {
                default_paddle_bindings()[i].clone()
            }
        });
        let state = Self {
            inner: Mutex::new(DesktopInner {
                port: saved.port,
                force_xbox: target_mode == "xbox",
                target_mode,
                preset: saved.preset,
                deadzone: saved.deadzone.clamp(0.0, 0.50),
                gyro_mode,
                gyro_activation,
                gyro_sensitivity: saved.gyro_sensitivity.clamp(0.2, 4.0),
                gyro_invert_x: saved.gyro_invert_x,
                gyro_invert_y: saved.gyro_invert_y,
                paddle_bindings,
                #[cfg(debug_assertions)]
                debug_overrides: DebugOverrides::default(),
                vigem_ready: false,
                dry_run: false,
                adb_active: false,
                last_error: None,
                engine: None,
            }),
        };
        let _ = state.start_engine();
        state
    }

    pub fn start_engine(&self) -> Result<(), String> {
        let mut guard = self.inner.lock().map_err(|_| "state lock poisoned".to_string())?;
        if let Some(mut old) = guard.engine.take() {
            old.shutdown();
        }

        let profile = build_profile_from_inner(&guard);
        let (initial_target, policy) = resolve_target_mode(&guard.target_mode);
        let net_cfg = NetConfig::on_port(guard.port);

        if VigemBackend::probe_driver().is_ok() {
            match CoreEngine::start_with_policy(net_cfg.clone(), initial_target, policy, profile.clone()) {
                Ok(engine) => {
                    guard.vigem_ready = true;
                    guard.dry_run = false;
                    guard.last_error = None;
                    guard.engine = Some(engine);
                    return Ok(());
                }
                Err(err) => {
                    guard.last_error = Some(err.to_string());
                }
            }
        } else {
            guard.last_error = Some("ViGEmBus driver not detected; running in dry-run monitor mode".to_string());
        }

        let (net, rx) = NetHandle::start(net_cfg).map_err(|e| e.to_string())?;
        let mock_factory: BackendFactory = Arc::new(|kind, tx| {
            let _ = create_backend; // keeps import symmetry if switched later
            let _ = tx;
            Ok(Box::new(MockBackend::new(kind)))
        });
        let engine = CoreEngine::start_with_factory_and_trust(
            net,
            rx,
            Box::new(MockBackend::new(initial_target)),
            Some(mock_factory),
            policy,
            profile,
            TrustStore::default_path(),
        );
        guard.vigem_ready = false;
        guard.dry_run = true;
        guard.engine = Some(engine);
        Ok(())
    }

    pub fn set_force_xbox(&self, force: bool) -> Result<StatusPayload, String> {
        self.set_target_mode(if force { "xbox" } else { "auto" })
    }

    pub fn set_target_mode(&self, mode: &str) -> Result<StatusPayload, String> {
        let normalized = mode.trim().to_ascii_lowercase();
        if !matches!(normalized.as_str(), "auto" | "ds4" | "xbox") {
            return Err(format!("unknown target mode `{mode}`"));
        }
        {
            let mut guard = self.inner.lock().map_err(|_| "state lock poisoned".to_string())?;
            guard.target_mode = normalized.clone();
            guard.force_xbox = normalized == "xbox";
            let (_, policy) = resolve_target_mode(&normalized);
            if let Some(engine) = guard.engine.as_ref() {
                engine.set_target_policy(policy);
            }
            save_settings(&guard);
        }
        Ok(self.status())
    }

    pub fn set_preset(&self, preset: &str) -> Result<StatusPayload, String> {
        if !matches!(preset, "default" | "nintendo-swap" | "fps-tight") {
            return Err(format!("unknown preset `{preset}`"));
        }
        {
            let mut guard = self.inner.lock().map_err(|_| "state lock poisoned".to_string())?;
            guard.preset = preset.to_string();
            apply_profile_locked(&guard);
            save_settings(&guard);
        }
        Ok(self.status())
    }

    pub fn set_deadzone(&self, deadzone: f32) -> Result<StatusPayload, String> {
        let clamped = deadzone.clamp(0.0, 0.50);
        {
            let mut guard = self.inner.lock().map_err(|_| "state lock poisoned".to_string())?;
            guard.deadzone = clamped;
            apply_profile_locked(&guard);
            save_settings(&guard);
        }
        Ok(self.status())
    }

    pub fn set_gyro_config(
        &self,
        mode: &str,
        activation: &str,
        sensitivity: f32,
        invert_x: bool,
        invert_y: bool,
    ) -> Result<StatusPayload, String> {
        let _ = parse_gyro_mode(mode)?;
        let _ = parse_gyro_activation(activation)?;
        {
            let mut guard = self.inner.lock().map_err(|_| "state lock poisoned".to_string())?;
            guard.gyro_mode = mode.trim().to_ascii_lowercase();
            guard.gyro_activation = activation.trim().to_ascii_lowercase();
            guard.gyro_sensitivity = sensitivity.clamp(0.2, 4.0);
            guard.gyro_invert_x = invert_x;
            guard.gyro_invert_y = invert_y;
            apply_profile_locked(&guard);
            save_settings(&guard);
        }
        Ok(self.status())
    }

    pub fn set_paddle_bindings(&self, bindings: [String; 4]) -> Result<StatusPayload, String> {
        for key in &bindings {
            let _ = parse_paddle_button(key)?;
        }
        let normalized = std::array::from_fn(|i| bindings[i].trim().to_ascii_lowercase());
        {
            let mut guard = self.inner.lock().map_err(|_| "state lock poisoned".to_string())?;
            guard.paddle_bindings = normalized;
            apply_profile_locked(&guard);
            save_settings(&guard);
        }
        Ok(self.status())
    }

    pub fn set_debug_overrides(&self, overrides: DebugOverrides) -> Result<StatusPayload, String> {
        #[cfg(debug_assertions)]
        {
            let mut guard = self.inner.lock().map_err(|_| "state lock poisoned".to_string())?;
            guard.debug_overrides = overrides;
        }
        #[cfg(not(debug_assertions))]
        let _ = overrides;
        Ok(self.status())
    }

    pub fn toggle_adb(&self, enable: bool) -> Result<StatusPayload, String> {
        let port = {
            let guard = self.inner.lock().map_err(|_| "state lock poisoned".to_string())?;
            guard.port
        };
        let spec = format!("tcp:{port}");
        let args: Vec<&str> = if enable {
            vec!["reverse", &spec, &spec]
        } else {
            vec!["reverse", "--remove", &spec]
        };

        let out = Command::new("adb")
            .args(args)
            .output()
            .map_err(|e| format!("failed to invoke `adb`: {e}"))?;

        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            return Err(if err.is_empty() {
                "adb reverse command failed".to_string()
            } else {
                err
            });
        }

        if let Ok(mut guard) = self.inner.lock() {
            guard.adb_active = enable;
            guard.last_error = None;
        }
        Ok(self.status())
    }

    pub fn set_security_mode(&self, mode: &str) -> Result<StatusPayload, String> {
        let parsed = match mode.trim().to_ascii_lowercase().as_str() {
            "free" => SecurityMode::Free,
            "encrypted" => SecurityMode::Encrypted,
            other => return Err(format!("unknown security mode `{other}`")),
        };
        {
            let guard = self.inner.lock().map_err(|_| "state lock poisoned".to_string())?;
            let Some(engine) = guard.engine.as_ref() else {
                return Err("engine is not running".to_string());
            };
            engine
                .set_security_mode(parsed)
                .map_err(|e| e.to_string())?;
        }
        Ok(self.status())
    }

    pub fn rotate_pairing_code(&self) -> Result<StatusPayload, String> {
        {
            let guard = self.inner.lock().map_err(|_| "state lock poisoned".to_string())?;
            let Some(engine) = guard.engine.as_ref() else {
                return Err("engine is not running".to_string());
            };
            engine.rotate_pairing_code();
        }
        Ok(self.status())
    }

    pub fn approve_device(
        &self,
        pair_id: &str,
        choice: &str,
        custom_value: Option<u64>,
        custom_unit: Option<String>,
    ) -> Result<StatusPayload, String> {
        let duration = resolve_duration_choice(choice, custom_value, custom_unit.as_deref())?;
        {
            let guard = self.inner.lock().map_err(|_| "state lock poisoned".to_string())?;
            let Some(engine) = guard.engine.as_ref() else {
                return Err("engine is not running".to_string());
            };
            engine
                .approve_pending_device(pair_id, duration)
                .map_err(|e| e.to_string())?;
        }
        Ok(self.status())
    }

    pub fn deny_device(&self, pair_id: &str) -> Result<StatusPayload, String> {
        {
            let guard = self.inner.lock().map_err(|_| "state lock poisoned".to_string())?;
            let Some(engine) = guard.engine.as_ref() else {
                return Err("engine is not running".to_string());
            };
            engine.deny_pending_device(pair_id);
        }
        Ok(self.status())
    }

    pub fn set_device_enabled(&self, device_id: &str, enabled: bool) -> Result<StatusPayload, String> {
        {
            let guard = self.inner.lock().map_err(|_| "state lock poisoned".to_string())?;
            let Some(engine) = guard.engine.as_ref() else {
                return Err("engine is not running".to_string());
            };
            engine
                .set_device_enabled(device_id, enabled)
                .map_err(|e| e.to_string())?;
        }
        Ok(self.status())
    }

    pub fn set_device_duration(
        &self,
        device_id: &str,
        choice: &str,
        custom_value: Option<u64>,
        custom_unit: Option<String>,
    ) -> Result<StatusPayload, String> {
        let duration = resolve_duration_choice(choice, custom_value, custom_unit.as_deref())?;
        {
            let guard = self.inner.lock().map_err(|_| "state lock poisoned".to_string())?;
            let Some(engine) = guard.engine.as_ref() else {
                return Err("engine is not running".to_string());
            };
            engine
                .set_device_duration(device_id, duration)
                .map_err(|e| e.to_string())?;
        }
        Ok(self.status())
    }

    pub fn revoke_device(&self, device_id: &str) -> Result<StatusPayload, String> {
        {
            let guard = self.inner.lock().map_err(|_| "state lock poisoned".to_string())?;
            let Some(engine) = guard.engine.as_ref() else {
                return Err("engine is not running".to_string());
            };
            engine.revoke_device(device_id).map_err(|e| e.to_string())?;
        }
        Ok(self.status())
    }

    pub fn send_rumble_pulse(&self) -> Result<(), String> {
        let guard = self.inner.lock().map_err(|_| "state lock poisoned".to_string())?;
        let Some(engine) = guard.engine.as_ref() else {
            return Err("engine is not running".to_string());
        };
        if !engine.snapshot().connected {
            return Err("connect a phone first to test haptic rumble".to_string());
        }
        engine.send_feedback(FeedbackEvent::Rumble {
            large_motor: 230,
            small_motor: 180,
        });
        std::thread::sleep(std::time::Duration::from_millis(320));
        engine.send_feedback(FeedbackEvent::Rumble {
            large_motor: 0,
            small_motor: 0,
        });
        Ok(())
    }

    pub fn status(&self) -> StatusPayload {
        let lan_ip = detect_lan_ipv4()
            .map(|ip| ip.to_string())
            .unwrap_or_else(|| "127.0.0.1".to_string());

        let empty_sec = SecuritySnapshot {
            mode: SecurityMode::Free,
            pairing_code: String::new(),
            code_expires_in_secs: 0,
            pair_uri: String::new(),
            qr_svg: String::new(),
            pending_approvals: Vec::new(),
            trusted_devices: Vec::new(),
            connected_device_id: None,
            connected_device_name: None,
        };

        let Ok(guard) = self.inner.lock() else {
            return StatusPayload {
                debug_build: cfg!(debug_assertions),
                debug_overrides: DebugOverrides::default(),
                lan_ip,
                port: 5555,
                active_target: TargetKind::DualShock4.display_name().to_string(),
                phone_layout: None,
                force_xbox: false,
                target_mode: "auto".to_string(),
                preset: "default".to_string(),
                deadzone: 0.08,
                gyro_mode: default_gyro_mode(),
                gyro_activation: default_gyro_activation(),
                gyro_sensitivity: default_gyro_sensitivity(),
                gyro_invert_x: false,
                gyro_invert_y: false,
                paddle_bindings: default_paddle_bindings(),
                lightbar: None,
                connected: false,
                client_addr: None,
                packet_rate_hz: 0,
                dropped_packets: 0,
                vigem_ready: false,
                dry_run: true,
                adb_active: false,
                last_error: Some("state lock poisoned".to_string()),
                state: CanonicalState::default(),
                security: empty_sec,
            };
        };

        let snap = guard.engine.as_ref().map(|e| e.snapshot());
        let sec = guard
            .engine
            .as_ref()
            .map(|e| e.security_snapshot())
            .unwrap_or(empty_sec);

        #[cfg_attr(not(debug_assertions), allow(unused_mut))]
        let mut payload = match snap {
            Some(s) => StatusPayload {
                debug_build: cfg!(debug_assertions),
                debug_overrides: active_debug_overrides(&guard),
                lan_ip,
                port: guard.port,
                active_target: s.target.display_name().to_string(),
                phone_layout: s.client_target_hint.map(|t| t.display_name().to_string()),
                force_xbox: guard.force_xbox,
                target_mode: guard.target_mode.clone(),
                preset: guard.preset.clone(),
                deadzone: guard.deadzone,
                gyro_mode: guard.gyro_mode.clone(),
                gyro_activation: guard.gyro_activation.clone(),
                gyro_sensitivity: guard.gyro_sensitivity,
                gyro_invert_x: guard.gyro_invert_x,
                gyro_invert_y: guard.gyro_invert_y,
                paddle_bindings: guard.paddle_bindings.clone(),
                lightbar: s.lightbar,
                connected: s.connected,
                client_addr: s.client.map(|c| format!("{:?} {}", c.transport, c.addr)),
                packet_rate_hz: s.packet_rate_hz,
                dropped_packets: s.dropped_packets,
                vigem_ready: guard.vigem_ready,
                dry_run: guard.dry_run,
                adb_active: guard.adb_active,
                last_error: guard.last_error.clone(),
                state: s.latest_state,
                security: sec,
            },
            None => StatusPayload {
                debug_build: cfg!(debug_assertions),
                debug_overrides: active_debug_overrides(&guard),
                lan_ip,
                port: guard.port,
                active_target: TargetKind::DualShock4.display_name().to_string(),
                phone_layout: None,
                force_xbox: guard.force_xbox,
                target_mode: guard.target_mode.clone(),
                preset: guard.preset.clone(),
                deadzone: guard.deadzone,
                gyro_mode: guard.gyro_mode.clone(),
                gyro_activation: guard.gyro_activation.clone(),
                gyro_sensitivity: guard.gyro_sensitivity,
                gyro_invert_x: guard.gyro_invert_x,
                gyro_invert_y: guard.gyro_invert_y,
                paddle_bindings: guard.paddle_bindings.clone(),
                lightbar: None,
                connected: false,
                client_addr: None,
                packet_rate_hz: 0,
                dropped_packets: 0,
                vigem_ready: guard.vigem_ready,
                dry_run: guard.dry_run,
                adb_active: guard.adb_active,
                last_error: guard.last_error.clone(),
                state: CanonicalState::default(),
                security: sec,
            },
        };

        #[cfg(debug_assertions)]
        apply_debug_overrides(&mut payload, &guard.debug_overrides);

        payload
    }

    pub fn shutdown(&self) {
        if let Ok(mut guard) = self.inner.lock() {
            let port = guard.port;
            let adb_active = guard.adb_active;
            if let Some(mut engine) = guard.engine.take() {
                engine.shutdown();
            }
            if adb_active {
                let spec = format!("tcp:{port}");
                let _ = Command::new("adb").args(["reverse", "--remove", &spec]).output();
                guard.adb_active = false;
            }
        }
    }
}

fn resolve_target_mode(mode: &str) -> (TargetKind, TargetPolicy) {
    match mode {
        "xbox" => (TargetKind::XboxSeries, TargetPolicy::Fixed(TargetKind::XboxSeries)),
        "ds4" => (TargetKind::DualShock4, TargetPolicy::Fixed(TargetKind::DualShock4)),
        _ => (TargetKind::DualShock4, TargetPolicy::FollowClient),
    }
}

fn resolve_duration_choice(
    choice: &str,
    custom_value: Option<u64>,
    custom_unit: Option<&str>,
) -> Result<TrustDuration, String> {
    match choice.trim().to_ascii_lowercase().as_str() {
        "once" => Ok(TrustDuration::Once),
        "always" => Ok(TrustDuration::Always),
        "custom" => {
            let val = custom_value.unwrap_or(0);
            if val == 0 {
                return Err("custom duration value must be at least 1".to_string());
            }
            let mult = match custom_unit
                .unwrap_or("hours")
                .trim()
                .to_ascii_lowercase()
                .as_str()
            {
                "m" | "min" | "mins" | "minute" | "minutes" => 60,
                "h" | "hr" | "hrs" | "hour" | "hours" => 3600,
                "d" | "day" | "days" => 86_400,
                other => return Err(format!("invalid time unit `{other}`")),
            };
            val.checked_mul(mult)
                .map(TrustDuration::CustomSeconds)
                .ok_or_else(|| "duration overflow".to_string())
        }
        other => parse_duration_str(other).map_err(|e| e.to_string()),
    }
}

fn apply_profile_locked(inner: &DesktopInner) {
    let profile = build_profile_from_inner(inner);
    if let Some(engine) = inner.engine.as_ref() {
        engine.set_profile(profile);
    }
}

fn parse_gyro_mode(raw: &str) -> Result<GyroAimMode, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "off" => Ok(GyroAimMode::Off),
        "right_stick" | "stick" => Ok(GyroAimMode::RightStick),
        "mouse" => Ok(GyroAimMode::Mouse),
        other => Err(format!("unknown gyro mode `{other}`")),
    }
}

fn parse_gyro_activation(raw: &str) -> Result<GyroActivation, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "always" => Ok(GyroActivation::Always),
        "left_trigger" | "lt" => Ok(GyroActivation::LeftTrigger),
        "left_bumper" | "lb" => Ok(GyroActivation::LeftBumper),
        other => Err(format!("unknown gyro activation `{other}`")),
    }
}

fn parse_paddle_button(raw: &str) -> Result<CanonicalButton, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "south" => Ok(CanonicalButton::South),
        "east" => Ok(CanonicalButton::East),
        "west" => Ok(CanonicalButton::West),
        "north" => Ok(CanonicalButton::North),
        "l1" | "lb" => Ok(CanonicalButton::L1),
        "r1" | "rb" => Ok(CanonicalButton::R1),
        "l3" => Ok(CanonicalButton::L3),
        "r3" => Ok(CanonicalButton::R3),
        "start" | "options" => Ok(CanonicalButton::Start),
        "select" | "create" => Ok(CanonicalButton::Select),
        "dpad_up" => Ok(CanonicalButton::DpadUp),
        "dpad_down" => Ok(CanonicalButton::DpadDown),
        "dpad_left" => Ok(CanonicalButton::DpadLeft),
        "dpad_right" => Ok(CanonicalButton::DpadRight),
        "guide" => Ok(CanonicalButton::Guide),
        "capture" => Ok(CanonicalButton::Capture),
        other => Err(format!("unknown paddle binding `{other}`")),
    }
}

fn build_profile_from_inner(inner: &DesktopInner) -> MappingProfile {
    let mut profile = match inner.preset.as_str() {
        "nintendo-swap" => MappingProfile::nintendo_swap(),
        "fps-tight" => MappingProfile::fps_tight(),
        _ => MappingProfile::default(),
    };
    profile.left_stick.inner_deadzone = inner.deadzone;
    profile.right_stick.inner_deadzone = inner.deadzone;
    if let Ok(mode) = parse_gyro_mode(&inner.gyro_mode) {
        profile.gyro.mode = mode;
    }
    if let Ok(act) = parse_gyro_activation(&inner.gyro_activation) {
        profile.gyro.activation = act;
    }
    profile.gyro.sensitivity = inner.gyro_sensitivity.clamp(0.2, 4.0);
    profile.gyro.invert_x = inner.gyro_invert_x;
    profile.gyro.invert_y = inner.gyro_invert_y;
    for (i, key) in inner.paddle_bindings.iter().enumerate() {
        if let Ok(btn) = parse_paddle_button(key) {
            profile.paddle_bindings[i] = btn;
        }
    }
    profile
}

#[cfg(debug_assertions)]
fn active_debug_overrides(inner: &DesktopInner) -> DebugOverrides {
    inner.debug_overrides.clone()
}

#[cfg(not(debug_assertions))]
fn active_debug_overrides(_inner: &DesktopInner) -> DebugOverrides {
    DebugOverrides::default()
}

#[cfg(debug_assertions)]
fn apply_debug_overrides(payload: &mut StatusPayload, ov: &DebugOverrides) {
    if ov.anonymize_names {
        payload.lan_ip = "192.168.1.10".to_string();
        if payload.client_addr.is_some() {
            payload.client_addr = Some("UDP 192.168.1.24:54321".to_string());
        }
        payload.security.connected_device_id = Some("gp-anon-device".to_string());
        for (i, dev) in payload.security.trusted_devices.iter_mut().enumerate() {
            dev.device_name = format!("Anonymous Phone {}", i + 1);
            dev.device_id = format!("gp-anon-{:02}", i + 1);
            dev.last_ip = Some(format!("192.168.1.{}", 24 + i));
        }
    }

    let custom_name = ov.custom_device_name.trim();
    if !custom_name.is_empty() {
        payload.security.connected_device_name = Some(custom_name.to_string());
        if let Some(first) = payload.security.trusted_devices.first_mut() {
            first.device_name = custom_name.to_string();
        }
    } else if ov.anonymize_names && payload.security.connected_device_name.is_some() {
        payload.security.connected_device_name = Some("Anonymous Phone".to_string());
    }

    if ov.simulate_connected {
        payload.connected = true;
        payload.packet_rate_hz = payload.packet_rate_hz.max(240);
        if payload.client_addr.is_none() {
            payload.client_addr = Some("UDP 192.168.1.24:54321".to_string());
        }
        if payload.security.connected_device_name.is_none() {
            payload.security.connected_device_name = Some(if !custom_name.is_empty() {
                custom_name.to_string()
            } else if ov.anonymize_names {
                "Anonymous Phone".to_string()
            } else {
                "Pixel 9 Pro".to_string()
            });
        }
    }

    match ov.preview_layout.as_str() {
        "ps5" | "ds4" => {
            payload.target_mode = "ds4".to_string();
            payload.active_target = TargetKind::DualShock4.display_name().to_string();
            payload.phone_layout = Some(TargetKind::DualShock4.display_name().to_string());
        }
        "xbox" => {
            payload.target_mode = "xbox".to_string();
            payload.active_target = TargetKind::XboxSeries.display_name().to_string();
            payload.phone_layout = Some(TargetKind::XboxSeries.display_name().to_string());
        }
        _ => {}
    }

    if ov.demo_inputs {
        payload.state.lx = 12800;
        payload.state.ly = 18500;
        payload.state.rx = -11000;
        payload.state.ry = 9400;
        payload.state.lt = 190;
        payload.state.rt = 250;
        payload.state.set_button(CanonicalButton::South, true);
        payload.state.set_button(CanonicalButton::L1, true);
        if payload.lightbar.is_none() {
            payload.lightbar = Some([64, 156, 255]);
        }
    }
}
