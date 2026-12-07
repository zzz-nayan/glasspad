use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};

use glasspad_core::backend::mock::MockBackend;
use glasspad_core::backend::vigem::VigemBackend;
use glasspad_core::{
    create_backend, detect_lan_ipv4, now_unix_secs, parse_duration_str, BackendFactory,
    CanonicalButton, CanonicalState, CoreEngine, EngineError, FeedbackEvent, GyroActivation,
    GyroAimMode, MappingProfile, NetConfig, NetHandle, PairingManager, SecurityMode,
    SecuritySnapshot, TargetKind, TargetPolicy, TrustDuration, TrustStore,
};
use serde::{Deserialize, Serialize};

const MIN_LISTEN_PORT: u16 = 1024;
const DEFAULT_LISTEN_PORT: u16 = 5555;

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
            port: DEFAULT_LISTEN_PORT,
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

fn load_settings_from(path: Option<&Path>) -> PersistedSettings {
    let Some(path) = path else {
        return PersistedSettings::default();
    };
    fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_settings(inner: &DesktopInner) {
    let Some(path) = inner.settings_path.as_ref() else {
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

#[derive(Debug, Clone, Deserialize, Default)]
pub struct SettingsUpdate {
    pub port: Option<u16>,
    pub target_mode: Option<String>,
    pub preset: Option<String>,
    pub deadzone: Option<f32>,
    pub gyro_mode: Option<String>,
    pub gyro_activation: Option<String>,
    pub gyro_sensitivity: Option<f32>,
    pub gyro_invert_x: Option<bool>,
    pub gyro_invert_y: Option<bool>,
    pub paddle_bindings: Option<[String; 4]>,
    pub security_mode: Option<String>,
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
    pub engine_running: bool,
    pub port_conflict: bool,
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
    settings_path: Option<PathBuf>,
    trust_path: PathBuf,
    force_mock_backend: bool,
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
    port_conflict: bool,
    adb_active: bool,
    last_error: Option<String>,
    fallback_pairing: PairingManager,
    engine: Option<CoreEngine>,
}

impl DesktopState {
    pub fn new() -> Self {
        let state = Self::new_unstarted(settings_path(), TrustStore::default_path(), false);
        let _ = state.start_engine();
        state
    }

    fn new_unstarted(
        settings_file: Option<PathBuf>,
        trust_path: PathBuf,
        force_mock_backend: bool,
    ) -> Self {
        let saved = load_settings_from(settings_file.as_deref());
        let port = if saved.port >= MIN_LISTEN_PORT {
            saved.port
        } else {
            DEFAULT_LISTEN_PORT
        };
        let target_mode = if saved.force_xbox {
            "xbox".to_string()
        } else if matches!(saved.target_mode.as_str(), "auto" | "ds4" | "xbox") {
            saved.target_mode
        } else {
            "auto".to_string()
        };
        let preset = if matches!(saved.preset.as_str(), "default" | "nintendo-swap" | "fps-tight") {
            saved.preset
        } else {
            "default".to_string()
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
        Self {
            inner: Mutex::new(DesktopInner {
                settings_path: settings_file,
                trust_path,
                force_mock_backend,
                port,
                force_xbox: target_mode == "xbox",
                target_mode,
                preset,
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
                port_conflict: false,
                adb_active: false,
                last_error: None,
                fallback_pairing: PairingManager::new(),
                engine: None,
            }),
        }
    }

    pub fn start_engine(&self) -> Result<(), String> {
        let mut guard = self.inner.lock().map_err(|_| "state lock poisoned".to_string())?;
        start_engine_locked(&mut guard)
    }

    pub fn retry_engine(&self) -> Result<StatusPayload, String> {
        {
            let mut guard = self.inner.lock().map_err(|_| "state lock poisoned".to_string())?;
            let _ = start_engine_locked(&mut guard);
        }
        Ok(self.status())
    }

    pub fn set_port(&self, port: u16) -> Result<StatusPayload, String> {
        self.update_settings(SettingsUpdate {
            port: Some(port),
            ..Default::default()
        })
    }

    pub fn update_settings(&self, update: SettingsUpdate) -> Result<StatusPayload, String> {
        if let Some(port) = update.port {
            validate_port(port)?;
        }
        let next_target_mode = match update.target_mode.as_deref() {
            Some(mode) => Some(validate_target_mode(mode)?),
            None => None,
        };
        let next_preset = match update.preset.as_deref() {
            Some(preset) => Some(validate_preset(preset)?),
            None => None,
        };
        let next_deadzone = match update.deadzone {
            Some(dz) => {
                if dz.is_nan() {
                    return Err("deadzone must be a valid number".to_string());
                }
                Some(dz.clamp(0.0, 0.50))
            }
            None => None,
        };
        let next_gyro_mode = match update.gyro_mode.as_deref() {
            Some(mode) => {
                let _ = parse_gyro_mode(mode)?;
                Some(mode.trim().to_ascii_lowercase())
            }
            None => None,
        };
        let next_gyro_activation = match update.gyro_activation.as_deref() {
            Some(act) => {
                let _ = parse_gyro_activation(act)?;
                Some(act.trim().to_ascii_lowercase())
            }
            None => None,
        };
        let next_gyro_sens = match update.gyro_sensitivity {
            Some(s) => {
                if s.is_nan() {
                    return Err("gyro sensitivity must be a valid number".to_string());
                }
                Some(s.clamp(0.2, 4.0))
            }
            None => None,
        };
        let next_paddles = match update.paddle_bindings {
            Some(bindings) => {
                for key in &bindings {
                    let _ = parse_paddle_button(key)?;
                }
                Some(std::array::from_fn(|i| {
                    bindings[i].trim().to_ascii_lowercase()
                }))
            }
            None => None,
        };
        let next_security = match update.security_mode.as_deref() {
            Some(mode) => Some(parse_security_mode(mode)?),
            None => None,
        };

        {
            let mut guard = self.inner.lock().map_err(|_| "state lock poisoned".to_string())?;
            let prev_port = guard.port;
            let prev_adb = guard.adb_active;

            if let Some(mode) = next_target_mode {
                guard.target_mode = mode.clone();
                guard.force_xbox = mode == "xbox";
                let (_, policy) = resolve_target_mode(&mode);
                if let Some(engine) = guard.engine.as_ref() {
                    engine.set_target_policy(policy);
                }
            }
            if let Some(preset) = next_preset {
                guard.preset = preset;
            }
            if let Some(dz) = next_deadzone {
                guard.deadzone = dz;
            }
            if let Some(gm) = next_gyro_mode {
                guard.gyro_mode = gm;
            }
            if let Some(ga) = next_gyro_activation {
                guard.gyro_activation = ga;
            }
            if let Some(gs) = next_gyro_sens {
                guard.gyro_sensitivity = gs;
            }
            if let Some(ix) = update.gyro_invert_x {
                guard.gyro_invert_x = ix;
            }
            if let Some(iy) = update.gyro_invert_y {
                guard.gyro_invert_y = iy;
            }
            if let Some(paddles) = next_paddles {
                guard.paddle_bindings = paddles;
            }
            if let Some(sec_mode) = next_security {
                if let Some(engine) = guard.engine.as_ref() {
                    engine.set_security_mode(sec_mode).map_err(|e| e.to_string())?;
                } else {
                    let mut store = TrustStore::load_or_default(&guard.trust_path);
                    store.set_mode(sec_mode).map_err(|e| e.to_string())?;
                }
                if guard
                    .last_error
                    .as_deref()
                    .map(|e| e.starts_with("Trust store corrupted"))
                    .unwrap_or(false)
                {
                    guard.last_error = if guard.dry_run {
                        Some("ViGEmBus driver not detected; running in dry-run monitor mode".to_string())
                    } else {
                        None
                    };
                }
            }

            apply_profile_locked(&guard);

            let requested_port = update.port;
            let next_port = requested_port.unwrap_or(prev_port);
            let port_changed = next_port != prev_port;
            let should_rebind = port_changed || (requested_port.is_some() && guard.engine.is_none());

            if port_changed && prev_adb {
                let spec = format!("tcp:{prev_port}");
                let _ = Command::new("adb").args(["reverse", "--remove", &spec]).output();
                guard.adb_active = false;
            }

            guard.port = next_port;
            save_settings(&guard);

            if should_rebind {
                let _ = start_engine_locked(&mut guard);
            }
        }

        Ok(self.status())
    }

    pub fn set_force_xbox(&self, force: bool) -> Result<StatusPayload, String> {
        self.set_target_mode(if force { "xbox" } else { "auto" })
    }

    pub fn set_target_mode(&self, mode: &str) -> Result<StatusPayload, String> {
        self.update_settings(SettingsUpdate {
            target_mode: Some(mode.to_string()),
            ..Default::default()
        })
    }

    pub fn set_preset(&self, preset: &str) -> Result<StatusPayload, String> {
        self.update_settings(SettingsUpdate {
            preset: Some(preset.to_string()),
            ..Default::default()
        })
    }

    pub fn set_deadzone(&self, deadzone: f32) -> Result<StatusPayload, String> {
        self.update_settings(SettingsUpdate {
            deadzone: Some(deadzone),
            ..Default::default()
        })
    }

    pub fn set_gyro_config(
        &self,
        mode: &str,
        activation: &str,
        sensitivity: f32,
        invert_x: bool,
        invert_y: bool,
    ) -> Result<StatusPayload, String> {
        self.update_settings(SettingsUpdate {
            gyro_mode: Some(mode.to_string()),
            gyro_activation: Some(activation.to_string()),
            gyro_sensitivity: Some(sensitivity),
            gyro_invert_x: Some(invert_x),
            gyro_invert_y: Some(invert_y),
            ..Default::default()
        })
    }

    pub fn set_paddle_bindings(&self, bindings: [String; 4]) -> Result<StatusPayload, String> {
        self.update_settings(SettingsUpdate {
            paddle_bindings: Some(bindings),
            ..Default::default()
        })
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
        let parsed = parse_security_mode(mode)?;
        {
            let mut guard = self.inner.lock().map_err(|_| "state lock poisoned".to_string())?;
            if let Some(engine) = guard.engine.as_ref() {
                engine
                    .set_security_mode(parsed)
                    .map_err(|e| e.to_string())?;
            } else {
                let mut store = TrustStore::load_or_default(&guard.trust_path);
                store.set_mode(parsed).map_err(|e| e.to_string())?;
            }
            if guard
                .last_error
                .as_deref()
                .map(|e| e.starts_with("Trust store corrupted"))
                .unwrap_or(false)
            {
                guard.last_error = if guard.dry_run {
                    Some("ViGEmBus driver not detected; running in dry-run monitor mode".to_string())
                } else {
                    None
                };
            }
        }
        Ok(self.status())
    }

    pub fn rotate_pairing_code(&self) -> Result<StatusPayload, String> {
        {
            let mut guard = self.inner.lock().map_err(|_| "state lock poisoned".to_string())?;
            if let Some(engine) = guard.engine.as_ref() {
                engine.rotate_pairing_code();
            } else {
                guard.fallback_pairing.rotate_code();
            }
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
            if let Some(engine) = guard.engine.as_ref() {
                engine
                    .set_device_enabled(device_id, enabled)
                    .map_err(|e| e.to_string())?;
            } else {
                let mut store = TrustStore::load(&guard.trust_path).map_err(|e| e.to_string())?;
                store
                    .set_enabled(device_id, enabled)
                    .map_err(|e| e.to_string())?;
            }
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
            if let Some(engine) = guard.engine.as_ref() {
                engine
                    .set_device_duration(device_id, duration)
                    .map_err(|e| e.to_string())?;
            } else {
                let mut store = TrustStore::load(&guard.trust_path).map_err(|e| e.to_string())?;
                store
                    .set_duration(device_id, duration, now_unix_secs())
                    .map_err(|e| e.to_string())?;
            }
        }
        Ok(self.status())
    }

    pub fn revoke_device(&self, device_id: &str) -> Result<StatusPayload, String> {
        {
            let guard = self.inner.lock().map_err(|_| "state lock poisoned".to_string())?;
            if let Some(engine) = guard.engine.as_ref() {
                engine.revoke_device(device_id).map_err(|e| e.to_string())?;
            } else {
                let mut store = TrustStore::load(&guard.trust_path).map_err(|e| e.to_string())?;
                store.revoke(device_id).map_err(|e| e.to_string())?;
            }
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

        let Ok(mut guard) = self.inner.lock() else {
            return StatusPayload {
                debug_build: cfg!(debug_assertions),
                debug_overrides: DebugOverrides::default(),
                lan_ip,
                port: DEFAULT_LISTEN_PORT,
                engine_running: false,
                port_conflict: false,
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
        let engine_running = snap.is_some();
        let sec = match guard.engine.as_ref() {
            Some(e) => e.security_snapshot(),
            None => fallback_security_snapshot(&mut guard, &lan_ip),
        };
        let (fallback_target, _) = resolve_target_mode(&guard.target_mode);

        #[cfg_attr(not(debug_assertions), allow(unused_mut))]
        let mut payload = match snap {
            Some(s) => StatusPayload {
                debug_build: cfg!(debug_assertions),
                debug_overrides: active_debug_overrides(&guard),
                lan_ip,
                port: guard.port,
                engine_running,
                port_conflict: guard.port_conflict,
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
                engine_running,
                port_conflict: guard.port_conflict,
                active_target: fallback_target.display_name().to_string(),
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

fn start_engine_locked(guard: &mut DesktopInner) -> Result<(), String> {
    if let Some(mut old) = guard.engine.take() {
        old.shutdown();
    }
    if let Err(err) = validate_port(guard.port) {
        guard.vigem_ready = false;
        guard.dry_run = false;
        guard.port_conflict = false;
        guard.last_error = Some(err.clone());
        return Err(err);
    }

    let profile = build_profile_from_inner(guard);
    let (initial_target, policy) = resolve_target_mode(&guard.target_mode);
    let net_cfg = NetConfig::on_port(guard.port);

    let mut fallback_notice = None;
    if !guard.force_mock_backend && VigemBackend::probe_driver().is_ok() {
        match CoreEngine::start_with_policy_and_trust_path(
            net_cfg.clone(),
            initial_target,
            policy,
            profile.clone(),
            guard.trust_path.clone(),
        ) {
            Ok(engine) => {
                guard.vigem_ready = true;
                guard.dry_run = false;
                guard.port_conflict = false;
                guard.last_error = engine.trust_store_error().map(|e| {
                    format!("Trust store corrupted ({e}); locked in Encrypted mode for safety.")
                });
                guard.engine = Some(engine);
                return Ok(());
            }
            Err(EngineError::Net(io_err)) => {
                let (conflict, msg) = format_net_bind_error(guard.port, &io_err);
                guard.vigem_ready = true;
                guard.dry_run = false;
                guard.port_conflict = conflict;
                guard.last_error = Some(msg.clone());
                return Err(msg);
            }
            Err(err) => {
                fallback_notice = Some(err.to_string());
            }
        }
    } else if !guard.force_mock_backend {
        fallback_notice = Some("ViGEmBus driver not detected; running in dry-run monitor mode".to_string());
    }

    let (net, rx) = match NetHandle::start(net_cfg) {
        Ok(pair) => pair,
        Err(io_err) => {
            let (conflict, msg) = format_net_bind_error(guard.port, &io_err);
            guard.vigem_ready = false;
            guard.dry_run = false;
            guard.port_conflict = conflict;
            guard.last_error = Some(msg.clone());
            return Err(msg);
        }
    };
    let mock_factory: BackendFactory = Arc::new(|kind, tx| {
        let _ = create_backend;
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
        guard.trust_path.clone(),
    );
    guard.vigem_ready = false;
    guard.dry_run = true;
    guard.port_conflict = false;
    guard.last_error = engine
        .trust_store_error()
        .map(|e| format!("Trust store corrupted ({e}); locked in Encrypted mode for safety."))
        .or(fallback_notice);
    guard.engine = Some(engine);
    Ok(())
}

fn fallback_security_snapshot(guard: &mut DesktopInner, lan_ip: &str) -> SecuritySnapshot {
    let now = now_unix_secs();
    let store = TrustStore::load_or_default(&guard.trust_path);
    guard.fallback_pairing.ensure_fresh_code();
    guard.fallback_pairing.prune();
    let mode = store.mode();
    let pairing_code = guard.fallback_pairing.code().to_string();
    let code_expires_in_secs = guard.fallback_pairing.code_expires_in_secs();
    let pair_uri = guard.fallback_pairing.pair_uri(Some(lan_ip), guard.port);
    let qr_svg = guard.fallback_pairing.qr_svg(Some(lan_ip), guard.port);
    let trusted_devices = store.list_public(now, &[]);
    SecuritySnapshot {
        mode,
        pairing_code,
        code_expires_in_secs,
        pair_uri,
        qr_svg,
        pending_approvals: Vec::new(),
        trusted_devices,
        connected_device_id: None,
        connected_device_name: None,
    }
}

fn validate_port(port: u16) -> Result<(), String> {
    if port < MIN_LISTEN_PORT {
        return Err(format!(
            "Listen port {port} is reserved; choose a port between {MIN_LISTEN_PORT} and 65535."
        ));
    }
    Ok(())
}

fn validate_target_mode(raw: &str) -> Result<String, String> {
    let normalized = raw.trim().to_ascii_lowercase();
    if matches!(normalized.as_str(), "auto" | "ds4" | "xbox") {
        Ok(normalized)
    } else {
        Err(format!("unknown target mode `{raw}`"))
    }
}

fn validate_preset(raw: &str) -> Result<String, String> {
    let normalized = raw.trim().to_ascii_lowercase();
    if matches!(normalized.as_str(), "default" | "nintendo-swap" | "fps-tight") {
        Ok(normalized)
    } else {
        Err(format!("unknown preset `{raw}`"))
    }
}

fn parse_security_mode(raw: &str) -> Result<SecurityMode, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "free" => Ok(SecurityMode::Free),
        "encrypted" => Ok(SecurityMode::Encrypted),
        other => Err(format!("unknown security mode `{other}`")),
    }
}

fn is_addr_in_use(err: &io::Error) -> bool {
    let text = err.to_string().to_ascii_lowercase();
    err.kind() == io::ErrorKind::AddrInUse
        || err.raw_os_error() == Some(10048)
        || err.raw_os_error() == Some(98)
        || text.contains("10048")
        || text.contains("only one usage of each socket address")
        || text.contains("address already in use")
}

fn format_net_bind_error(port: u16, err: &io::Error) -> (bool, String) {
    if is_addr_in_use(err) {
        (
            true,
            format!(
                "Port {port} is already in use by another process (such as Glasspad CLI or another Glasspad session). Switch the listen port in Settings or close the other process, then reconnect."
            ),
        )
    } else {
        (false, format!("Network startup failed on port {port}: {err}"))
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::UdpSocket;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "glasspad_desktop_test_{tag}_{}_{}",
            std::process::id(),
            nanos
        ));
        let _ = fs::create_dir_all(&dir);
        dir
    }

    fn find_free_port() -> u16 {
        let sock = UdpSocket::bind("127.0.0.1:0").expect("bind ephemeral port");
        let port = sock.local_addr().expect("local_addr").port();
        drop(sock);
        if port >= MIN_LISTEN_PORT {
            port
        } else {
            25555
        }
    }

    #[test]
    fn port_conflict_reports_friendly_error_and_allows_settings_update_and_rebind() {
        let dir = temp_dir("port_conflict");
        let settings_file = dir.join("settings.json");
        let trust_file = dir.join("trusted_devices.json");

        // Hold a UDP port to simulate another process (e.g. glasspad CLI) occupying the listen port.
        let blocker = UdpSocket::bind("0.0.0.0:0").expect("bind blocker");
        let busy_port = blocker.local_addr().unwrap().port().max(MIN_LISTEN_PORT);
        let _blocker_guard = if blocker.local_addr().unwrap().port() == busy_port {
            Some(blocker)
        } else {
            drop(blocker);
            Some(UdpSocket::bind(("0.0.0.0", busy_port)).expect("bind busy_port"))
        };

        let seed = PersistedSettings {
            port: busy_port,
            ..Default::default()
        };
        fs::write(&settings_file, serde_json::to_string(&seed).unwrap()).unwrap();

        let state = DesktopState::new_unstarted(Some(settings_file.clone()), trust_file.clone(), true);
        let start_res = state.start_engine();
        assert!(start_res.is_err(), "expected port conflict error");

        let st = state.status();
        assert!(!st.engine_running);
        assert!(st.port_conflict);
        let err_msg = st.last_error.clone().unwrap_or_default();
        assert!(
            err_msg.contains(&busy_port.to_string()) && err_msg.contains("already in use"),
            "unexpected error message: {err_msg}"
        );

        // Even while engine is stopped due to port conflict, security mode & mapping settings still save cleanly.
        let st_sec = state.set_security_mode("encrypted").expect("set_security_mode should succeed without engine");
        assert_eq!(st_sec.security.mode, SecurityMode::Encrypted);
        assert!(!st_sec.security.pairing_code.is_empty());

        let free_port = find_free_port();
        let updated = state
            .update_settings(SettingsUpdate {
                port: Some(free_port),
                target_mode: Some("xbox".to_string()),
                preset: Some("fps-tight".to_string()),
                deadzone: Some(0.14),
                gyro_mode: Some("mouse".to_string()),
                gyro_activation: Some("left_trigger".to_string()),
                gyro_sensitivity: Some(2.2),
                gyro_invert_x: Some(true),
                gyro_invert_y: Some(false),
                paddle_bindings: Some([
                    "west".to_string(),
                    "north".to_string(),
                    "l1".to_string(),
                    "r1".to_string(),
                ]),
                security_mode: Some("free".to_string()),
            })
            .expect("update_settings should rebind cleanly");

        assert!(updated.engine_running);
        assert!(!updated.port_conflict);
        assert_eq!(updated.port, free_port);
        assert_eq!(updated.target_mode, "xbox");
        assert_eq!(updated.preset, "fps-tight");
        assert!((updated.deadzone - 0.14).abs() < 0.001);
        assert_eq!(updated.gyro_mode, "mouse");
        assert_eq!(updated.gyro_activation, "left_trigger");
        assert!((updated.gyro_sensitivity - 2.2).abs() < 0.001);
        assert!(updated.gyro_invert_x);
        assert!(!updated.gyro_invert_y);
        assert_eq!(updated.paddle_bindings, ["west", "north", "l1", "r1"]);
        assert_eq!(updated.security.mode, SecurityMode::Free);

        // Reload from persisted files to verify persistence.
        state.shutdown();
        let reloaded = DesktopState::new_unstarted(Some(settings_file), trust_file, true);
        let st2 = reloaded.status();
        assert_eq!(st2.port, free_port);
        assert_eq!(st2.target_mode, "xbox");
        assert_eq!(st2.preset, "fps-tight");
        assert_eq!(st2.gyro_mode, "mouse");

        reloaded.shutdown();
        drop(_blocker_guard);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_reserved_port_without_mutating_state() {
        let dir = temp_dir("bad_port");
        let state = DesktopState::new_unstarted(
            Some(dir.join("settings.json")),
            dir.join("trusted_devices.json"),
            true,
        );
        let err = state.set_port(80).unwrap_err();
        assert!(err.contains("1024"));
        assert_eq!(state.status().port, DEFAULT_LISTEN_PORT);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn corrupted_trust_store_fails_closed_to_encrypted_in_desktop_state() {
        let dir = temp_dir("corrupt_trust");
        let trust_file = dir.join("trusted_devices.json");
        fs::write(&trust_file, "{corrupt json").unwrap();
        let free_port = find_free_port();
        let settings_file = dir.join("settings.json");
        let seed = PersistedSettings {
            port: free_port,
            ..Default::default()
        };
        fs::write(&settings_file, serde_json::to_string(&seed).unwrap()).unwrap();

        let state = DesktopState::new_unstarted(Some(settings_file), trust_file, true);
        state.start_engine().expect("engine starts fail-closed");
        let st = state.status();
        assert_eq!(st.security.mode, SecurityMode::Encrypted);
        assert!(st.security.trusted_devices.is_empty());
        assert!(st.last_error.unwrap_or_default().contains("Trust store corrupted"));

        let reset = state.set_security_mode("encrypted").expect("explicit mode reset succeeds");
        assert_eq!(reset.security.mode, SecurityMode::Encrypted);
        assert!(
            !reset
                .last_error
                .as_deref()
                .unwrap_or("")
                .contains("Trust store corrupted")
        );

        state.shutdown();
        let _ = fs::remove_dir_all(&dir);
    }
}
