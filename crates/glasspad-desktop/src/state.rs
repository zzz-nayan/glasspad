use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, Mutex};

use glasspad_core::backend::mock::MockBackend;
use glasspad_core::backend::vigem::VigemBackend;
use glasspad_core::{
    create_backend, detect_lan_ipv4, parse_duration_str, BackendFactory, CanonicalState,
    CoreEngine, FeedbackEvent, MappingProfile, NetConfig, NetHandle, SecurityMode,
    SecuritySnapshot, TargetKind, TargetPolicy, TrustDuration, TrustStore,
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
}

fn default_target_mode() -> String {
    "auto".to_string()
}

impl Default for PersistedSettings {
    fn default() -> Self {
        Self {
            port: 5555,
            force_xbox: false,
            target_mode: default_target_mode(),
            preset: "default".to_string(),
            deadzone: 0.08,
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
    };
    if let Ok(json) = serde_json::to_string_pretty(&payload) {
        let _ = fs::write(path, json);
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct StatusPayload {
    pub lan_ip: String,
    pub port: u16,
    pub active_target: String,
    pub phone_layout: Option<String>,
    pub force_xbox: bool,
    pub target_mode: String,
    pub preset: String,
    pub deadzone: f32,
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
        let state = Self {
            inner: Mutex::new(DesktopInner {
                port: saved.port,
                force_xbox: target_mode == "xbox",
                target_mode,
                preset: saved.preset,
                deadzone: saved.deadzone.clamp(0.0, 0.50),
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

        let profile = build_profile(&guard.preset, guard.deadzone);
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
            let profile = build_profile(&guard.preset, guard.deadzone);
            if let Some(engine) = guard.engine.as_ref() {
                engine.set_profile(profile);
            }
            save_settings(&guard);
        }
        Ok(self.status())
    }

    pub fn set_deadzone(&self, deadzone: f32) -> Result<StatusPayload, String> {
        let clamped = deadzone.clamp(0.0, 0.50);
        {
            let mut guard = self.inner.lock().map_err(|_| "state lock poisoned".to_string())?;
            guard.deadzone = clamped;
            let profile = build_profile(&guard.preset, guard.deadzone);
            if let Some(engine) = guard.engine.as_ref() {
                engine.set_profile(profile);
            }
            save_settings(&guard);
        }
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
                lan_ip,
                port: 5555,
                active_target: TargetKind::DualShock4.display_name().to_string(),
                phone_layout: None,
                force_xbox: false,
                target_mode: "auto".to_string(),
                preset: "default".to_string(),
                deadzone: 0.08,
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

        match snap {
            Some(s) => StatusPayload {
                lan_ip,
                port: guard.port,
                active_target: s.target.display_name().to_string(),
                phone_layout: s.client_target_hint.map(|t| t.display_name().to_string()),
                force_xbox: guard.force_xbox,
                target_mode: guard.target_mode.clone(),
                preset: guard.preset.clone(),
                deadzone: guard.deadzone,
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
                lan_ip,
                port: guard.port,
                active_target: TargetKind::DualShock4.display_name().to_string(),
                phone_layout: None,
                force_xbox: guard.force_xbox,
                target_mode: guard.target_mode.clone(),
                preset: guard.preset.clone(),
                deadzone: guard.deadzone,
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
        }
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

fn build_profile(name: &str, deadzone: f32) -> MappingProfile {
    let mut profile = match name {
        "nintendo-swap" => MappingProfile::nintendo_swap(),
        "fps-tight" => MappingProfile::fps_tight(),
        _ => MappingProfile::default(),
    };
    profile.left_stick.inner_deadzone = deadzone;
    profile.right_stick.inner_deadzone = deadzone;
    profile
}
