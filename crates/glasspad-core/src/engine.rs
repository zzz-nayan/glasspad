use std::collections::HashMap;
use std::io;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, RwLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::backend::{create_backend, BackendError, ControllerBackend, FeedbackEvent, TargetKind};
use crate::discovery::detect_lan_ipv4;
use crate::input::{CanonicalButton, CanonicalState, ImuSample, TouchSample};
use crate::mapping::{compute_gyro_rate, GyroAimMode, MappingProfile};
use crate::net::{ClientAddr, NetConfig, NetEvent, NetHandle, TransportKind};
use crate::protocol::{encode_auth_frame, AuthControlMsg, ControlPacket};
use crate::security::{
    compute_auth_hmac, hex_decode, hex_encode, now_unix_secs, random_nonce_16, random_session_id,
    sanitize_device_name, validate_device_id, verify_auth_hmac, PairPollResolution,
    PairVerifyOutcome, PairingManager, PendingApprovalInfo, SecurityError, SecurityMode,
    SessionCipher, TrustDuration, TrustStore, TrustedDeviceInfo,
};

#[derive(Debug, Error)]
pub enum EngineError {
    #[error("network startup failed: {0}")]
    Net(#[from] io::Error),
    #[error("controller backend failed: {0}")]
    Backend(#[from] BackendError),
    #[error("security operation failed: {0}")]
    Security(#[from] SecurityError),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetPolicy {
    FollowClient,
    Fixed(TargetKind),
}

pub type BackendFactory =
    Arc<dyn Fn(TargetKind, Sender<FeedbackEvent>) -> Result<Box<dyn ControllerBackend>, BackendError> + Send + Sync>;

#[derive(Debug, Clone)]
pub struct EngineSnapshot {
    pub target: TargetKind,
    pub client_target_hint: Option<TargetKind>,
    pub policy: TargetPolicy,
    pub connected: bool,
    pub client: Option<ClientAddr>,
    pub packet_rate_hz: u64,
    pub dropped_packets: u64,
    pub lightbar: Option<[u8; 3]>,
    pub latest_state: CanonicalState,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SecuritySnapshot {
    pub mode: SecurityMode,
    pub pairing_code: String,
    pub code_expires_in_secs: u64,
    pub pair_uri: String,
    pub qr_svg: String,
    pub pending_approvals: Vec<PendingApprovalInfo>,
    pub trusted_devices: Vec<TrustedDeviceInfo>,
    pub connected_device_id: Option<String>,
    pub connected_device_name: Option<String>,
}

const MAX_PENDING_AUTH: usize = 64;

struct PendingAuthChallenge {
    device_name: String,
    key: [u8; 32],
    duration: TrustDuration,
    expires_at_unix: Option<u64>,
    client_nonce: Vec<u8>,
    server_nonce: [u8; 16],
    created_at: Instant,
}

struct SecurityRuntime {
    store: TrustStore,
    pairing: PairingManager,
    pending_auth: HashMap<String, PendingAuthChallenge>,
    host_ip: Option<String>,
    udp_port: u16,
}

impl SecurityRuntime {
    fn new(trust_path: PathBuf, udp_port: u16) -> Self {
        let store = TrustStore::load_or_default(trust_path);
        let host_ip = detect_lan_ipv4().map(|ip| ip.to_string());
        Self {
            store,
            pairing: PairingManager::new(),
            pending_auth: HashMap::new(),
            host_ip,
            udp_port,
        }
    }
}

/// Coordinates network reception, packet coalescing, encryption/pairing enforcement,
/// profile mapping, phone-driven target auto-switching, auto-center safety, and virtual controller submission.
pub struct CoreEngine {
    running: Arc<AtomicBool>,
    net: Arc<NetHandle>,
    profile: Arc<RwLock<MappingProfile>>,
    policy: Arc<RwLock<TargetPolicy>>,
    snapshot: Arc<Mutex<EngineSnapshot>>,
    security: Arc<Mutex<SecurityRuntime>>,
    feedback_tx: Sender<FeedbackEvent>,
    udp_local_addr: SocketAddr,
    tcp_local_addr: SocketAddr,
    worker: Option<JoinHandle<()>>,
}

impl CoreEngine {
    /// Starts the engine using a fixed ViGEmBus `TargetKind`.
    pub fn start(
        net_config: NetConfig,
        target: TargetKind,
        profile: MappingProfile,
    ) -> Result<Self, EngineError> {
        Self::start_with_policy(net_config, target, TargetPolicy::Fixed(target), profile)
    }

    /// Starts the engine with a configurable `TargetPolicy` (`FollowClient` or `Fixed`).
    pub fn start_with_policy(
        net_config: NetConfig,
        initial_target: TargetKind,
        policy: TargetPolicy,
        profile: MappingProfile,
    ) -> Result<Self, EngineError> {
        Self::start_with_policy_and_trust_path(
            net_config,
            initial_target,
            policy,
            profile,
            TrustStore::default_path(),
        )
    }

    /// Starts the engine with an explicit `TrustStore` file path.
    pub fn start_with_policy_and_trust_path(
        net_config: NetConfig,
        initial_target: TargetKind,
        policy: TargetPolicy,
        profile: MappingProfile,
        trust_path: PathBuf,
    ) -> Result<Self, EngineError> {
        let (net, event_rx) = NetHandle::start(net_config)?;
        let factory: BackendFactory = Arc::new(|target, tx| create_backend(target, Some(tx)));
        let backend = factory(initial_target, net.feedback_sender())?;
        Ok(Self::start_with_factory_and_trust(
            net,
            event_rx,
            backend,
            Some(factory),
            policy,
            profile,
            trust_path,
        ))
    }

    /// Starts the engine with a caller-supplied `ControllerBackend` (e.g., `MockBackend`)
    /// using an isolated temp trust store path defaulted to `Free` mode.
    pub fn start_with_parts(
        net: NetHandle,
        event_rx: Receiver<NetEvent>,
        backend: Box<dyn ControllerBackend>,
        profile: MappingProfile,
    ) -> Self {
        Self::start_with_factory(
            net,
            event_rx,
            backend,
            None,
            TargetPolicy::Fixed(TargetKind::XboxSeries),
            profile,
        )
    }

    /// Starts the engine with a custom `BackendFactory` for testing or dynamic target switching
    /// using an isolated temp trust store path defaulted to `Free` mode.
    pub fn start_with_factory(
        net: NetHandle,
        event_rx: Receiver<NetEvent>,
        backend: Box<dyn ControllerBackend>,
        factory: Option<BackendFactory>,
        initial_policy: TargetPolicy,
        profile: MappingProfile,
    ) -> Self {
        let isolated = std::env::temp_dir().join(format!(
            "glasspad_isolated_trust_{}.json",
            random_session_id()
        ));
        Self::start_with_factory_and_trust(
            net,
            event_rx,
            backend,
            factory,
            initial_policy,
            profile,
            isolated,
        )
    }

    pub fn start_with_factory_and_trust(
        net: NetHandle,
        event_rx: Receiver<NetEvent>,
        mut backend: Box<dyn ControllerBackend>,
        factory: Option<BackendFactory>,
        initial_policy: TargetPolicy,
        profile: MappingProfile,
        trust_path: PathBuf,
    ) -> Self {
        let mut current_target = backend.capabilities().target;
        let running = Arc::new(AtomicBool::new(true));
        let profile = Arc::new(RwLock::new(profile));
        let policy = Arc::new(RwLock::new(initial_policy));
        let snapshot = Arc::new(Mutex::new(EngineSnapshot {
            target: current_target,
            client_target_hint: None,
            policy: initial_policy,
            connected: false,
            client: None,
            packet_rate_hz: 0,
            dropped_packets: 0,
            lightbar: None,
            latest_state: CanonicalState::default(),
        }));

        let feedback_tx = net.feedback_sender();
        let udp_local_addr = net.udp_local_addr();
        let tcp_local_addr = net.tcp_local_addr();

        let runtime = SecurityRuntime::new(trust_path, udp_local_addr.port());
        net.set_encrypted_mode(runtime.store.mode() == SecurityMode::Encrypted);
        let security = Arc::new(Mutex::new(runtime));
        let net = Arc::new(net);

        let worker_running = Arc::clone(&running);
        let worker_net = Arc::clone(&net);
        let worker_profile = Arc::clone(&profile);
        let worker_policy = Arc::clone(&policy);
        let worker_snapshot = Arc::clone(&snapshot);
        let worker_security = Arc::clone(&security);

        let worker = thread::spawn(move || {
            let mut pkt_count: u64 = 0;
            let mut rate_tick = Instant::now();
            let mut last_hint: Option<TargetKind> = None;
            let mut last_raw_input = CanonicalState::default();
            let mut last_touch: Option<TouchSample> = None;
            let mut last_imu: Option<ImuSample> = None;
            let mut last_paddles: u8 = 0;
            let mut mouse_rem_x: f32 = 0.0;
            let mut mouse_rem_y: f32 = 0.0;

            while worker_running.load(Ordering::Relaxed) {
                let first = match event_rx.recv_timeout(Duration::from_millis(25)) {
                    Ok(ev) => Some(ev),
                    Err(mpsc::RecvTimeoutError::Timeout) => None,
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                };

                let mut latest_input = None;
                let mut ext_updated = false;
                let mut imu_updated = false;
                let mut timed_out = false;
                let mut connected_client = None;

                if let Some(ev) = first {
                    process_net_event(
                        ev,
                        &worker_net,
                        &worker_security,
                        &mut latest_input,
                        &mut last_touch,
                        &mut last_paddles,
                        &mut ext_updated,
                        &mut last_imu,
                        &mut imu_updated,
                        &mut timed_out,
                        &mut connected_client,
                        &mut last_hint,
                        &mut pkt_count,
                    );
                    while let Ok(ev) = event_rx.try_recv() {
                        process_net_event(
                            ev,
                            &worker_net,
                            &worker_security,
                            &mut latest_input,
                            &mut last_touch,
                            &mut last_paddles,
                            &mut ext_updated,
                            &mut last_imu,
                            &mut imu_updated,
                            &mut timed_out,
                            &mut connected_client,
                            &mut last_hint,
                            &mut pkt_count,
                        );
                    }
                }

                // Evaluate whether policy + client hint requires switching virtual controller target.
                let active_policy = worker_policy
                    .read()
                    .map(|p| *p)
                    .unwrap_or(TargetPolicy::FollowClient);
                let desired_target = match active_policy {
                    TargetPolicy::Fixed(t) => t,
                    TargetPolicy::FollowClient => last_hint.unwrap_or(current_target),
                };

                if desired_target != current_target && desired_target.is_supported_now() {
                    if let Some(ref build) = factory {
                        let _ = backend.submit(&CanonicalState::default());
                        let _ = backend.unplug();
                        if let Ok(next_backend) = build(desired_target, worker_net.feedback_sender())
                        {
                            backend = next_backend;
                            current_target = backend.capabilities().target;
                        }
                    }
                }

                if let Ok(mut snap) = worker_snapshot.lock() {
                    snap.target = current_target;
                    snap.client_target_hint = last_hint;
                    snap.policy = active_policy;
                }

                if let Some((raw, client)) = latest_input {
                    last_raw_input = raw;
                    let mapped = submit_mapped_state(
                        raw,
                        last_touch,
                        last_imu,
                        last_paddles,
                        imu_updated,
                        &worker_profile,
                        backend.as_mut(),
                        &mut mouse_rem_x,
                        &mut mouse_rem_y,
                    );
                    if let Ok(mut snap) = worker_snapshot.lock() {
                        snap.connected = true;
                        snap.client = Some(client);
                        snap.latest_state = mapped;
                    }
                } else if ext_updated || imu_updated {
                    let mapped = submit_mapped_state(
                        last_raw_input,
                        last_touch,
                        last_imu,
                        last_paddles,
                        imu_updated,
                        &worker_profile,
                        backend.as_mut(),
                        &mut mouse_rem_x,
                        &mut mouse_rem_y,
                    );
                    if let Ok(mut snap) = worker_snapshot.lock() {
                        snap.latest_state = mapped;
                    }
                } else if timed_out {
                    last_raw_input = CanonicalState::default();
                    last_touch = None;
                    last_imu = None;
                    last_paddles = 0;
                    last_hint = None;
                    mouse_rem_x = 0.0;
                    mouse_rem_y = 0.0;
                    if let Some(dev_id) = worker_net.clear_active_session() {
                        if let Ok(mut sec) = worker_security.lock() {
                            if matches!(sec.store.get(&dev_id), Some(d) if d.duration == TrustDuration::Once)
                            {
                                sec.store.remove_once_devices();
                            }
                        }
                    }
                    let neutral = CanonicalState::default();
                    let _ = backend.submit(&neutral);
                    if let Ok(mut snap) = worker_snapshot.lock() {
                        snap.connected = false;
                        snap.client = None;
                        snap.latest_state = neutral;
                    }
                } else if let Some(client) = connected_client {
                    if let Ok(mut snap) = worker_snapshot.lock() {
                        snap.connected = true;
                        snap.client = Some(client);
                    }
                }

                update_rate_if_due(&worker_snapshot, &worker_net, &mut pkt_count, &mut rate_tick);
            }

            let _ = backend.submit(&CanonicalState::default());
            let _ = backend.unplug();
            worker_net.request_stop();
        });

        Self {
            running,
            net,
            profile,
            policy,
            snapshot,
            security,
            feedback_tx,
            udp_local_addr,
            tcp_local_addr,
            worker: Some(worker),
        }
    }

    pub fn send_feedback(&self, event: FeedbackEvent) {
        let _ = self.feedback_tx.send(event);
    }

    pub fn set_profile(&self, next: MappingProfile) {
        if let Ok(mut guard) = self.profile.write() {
            *guard = next;
        }
    }

    pub fn profile(&self) -> MappingProfile {
        self.profile
            .read()
            .map(|p| p.clone())
            .unwrap_or_default()
    }

    pub fn set_target_policy(&self, next: TargetPolicy) {
        if let Ok(mut guard) = self.policy.write() {
            *guard = next;
        }
    }

    pub fn set_security_mode(&self, mode: SecurityMode) -> Result<(), EngineError> {
        let prev_mode = {
            let Ok(mut sec) = self.security.lock() else {
                return Ok(());
            };
            let prev = sec.store.mode();
            sec.store.set_mode(mode)?;
            if mode == SecurityMode::Encrypted {
                sec.pairing.ensure_fresh_code();
            } else {
                sec.pending_auth.clear();
                sec.pairing.clear_pending();
            }
            if prev != mode {
                sec.pending_auth.clear();
                sec.store.remove_once_devices();
            }
            prev
        };
        self.net.set_encrypted_mode(mode == SecurityMode::Encrypted);
        if prev_mode != mode {
            if let Ok(mut snap) = self.snapshot.lock() {
                snap.connected = false;
                snap.client = None;
                snap.latest_state = CanonicalState::default();
            }
        }
        Ok(())
    }

    pub fn trust_store_error(&self) -> Option<String> {
        self.security
            .lock()
            .ok()
            .and_then(|sec| sec.store.load_error().map(str::to_string))
    }

    pub fn rotate_pairing_code(&self) -> String {
        if let Ok(mut sec) = self.security.lock() {
            sec.pairing.rotate_code().to_string()
        } else {
            String::new()
        }
    }

    pub fn approve_pending_device(
        &self,
        pair_id: &str,
        duration: TrustDuration,
    ) -> Result<bool, EngineError> {
        let now = now_unix_secs();
        let (pending, session_id, expires_at_unix) = {
            let Ok(mut sec) = self.security.lock() else {
                return Ok(false);
            };
            let Some(pending) = sec.pairing.take_pending(pair_id) else {
                return Ok(false);
            };
            let expires_at_unix = match duration {
                TrustDuration::Once | TrustDuration::Always => None,
                TrustDuration::CustomSeconds(s) => Some(now.saturating_add(s)),
            };
            sec.store.upsert_device(
                pending.device_id.clone(),
                pending.device_name.clone(),
                Some(pending.remote_addr.ip().to_string()),
                pending.session_key,
                duration,
                now,
            )?;
            let session_id = random_session_id();
            sec.pairing.record_outcome(
                pair_id.to_string(),
                PairPollResolution::Approved {
                    session_id,
                    duration,
                    expires_at_unix,
                    server_proof_hex: pending.server_proof_hex.clone(),
                },
            );
            (pending, session_id, expires_at_unix)
        };

        let server_proof_hex = pending.server_proof_hex.clone();
        let client = ClientAddr {
            addr: pending.remote_addr,
            transport: if pending.is_tcp {
                TransportKind::Tcp
            } else {
                TransportKind::Udp
            },
        };
        let cipher = SessionCipher::new(
            session_id,
            pending.device_id,
            pending.device_name,
            pending.session_key,
            duration,
            expires_at_unix,
        );
        self.net.install_session_for_client(cipher, Some(client));

        let reply = AuthControlMsg::PairResult {
            pair_id: pair_id.to_string(),
            status: "approved".to_string(),
            session_id: Some(session_id),
            duration_label: Some(duration.label()),
            expires_at_unix,
            server_proof_hex: Some(server_proof_hex),
            reason: None,
        };
        if let Ok(frame) = encode_auth_frame(&reply) {
            self.net.send_to_client(client, &frame);
        }

        Ok(true)
    }

    pub fn deny_pending_device(&self, pair_id: &str) -> bool {
        let pending = {
            let Ok(mut sec) = self.security.lock() else {
                return false;
            };
            let Some(pending) = sec.pairing.take_pending(pair_id) else {
                return false;
            };
            sec.pairing
                .record_outcome(pair_id.to_string(), PairPollResolution::Denied);
            pending
        };

        let reply = AuthControlMsg::PairResult {
            pair_id: pair_id.to_string(),
            status: "denied".to_string(),
            session_id: None,
            duration_label: None,
            expires_at_unix: None,
            server_proof_hex: None,
            reason: Some("Connection denied on PC".to_string()),
        };
        if let Ok(frame) = encode_auth_frame(&reply) {
            let client = ClientAddr {
                addr: pending.remote_addr,
                transport: if pending.is_tcp {
                    TransportKind::Tcp
                } else {
                    TransportKind::Udp
                },
            };
            self.net.send_to_client(client, &frame);
        }
        true
    }

    pub fn set_device_enabled(&self, device_id: &str, enabled: bool) -> Result<bool, EngineError> {
        let changed = {
            let Ok(mut sec) = self.security.lock() else {
                return Ok(false);
            };
            sec.store.set_enabled(device_id, enabled)?
        };
        if !enabled {
            self.disconnect_device_if_active(device_id);
        }
        Ok(changed)
    }

    pub fn set_device_duration(
        &self,
        device_id: &str,
        duration: TrustDuration,
    ) -> Result<bool, EngineError> {
        let now = now_unix_secs();
        let changed = {
            let Ok(mut sec) = self.security.lock() else {
                return Ok(false);
            };
            sec.store.set_duration(device_id, duration, now)?
        };
        if duration == TrustDuration::Once {
            self.disconnect_device_if_active(device_id);
        }
        Ok(changed)
    }

    pub fn revoke_device(&self, device_id: &str) -> Result<bool, EngineError> {
        let removed = {
            let Ok(mut sec) = self.security.lock() else {
                return Ok(false);
            };
            sec.store.revoke(device_id)?
        };
        self.disconnect_device_if_active(device_id);
        Ok(removed)
    }

    fn disconnect_device_if_active(&self, device_id: &str) {
        let was_active = self.net.remove_sessions_for_device(device_id);
        if was_active {
            if let Ok(mut snap) = self.snapshot.lock() {
                snap.connected = false;
                snap.client = None;
                snap.latest_state = CanonicalState::default();
            }
        }
    }

    pub fn security_snapshot(&self) -> SecuritySnapshot {
        let now = now_unix_secs();
        let active_ids = self.net.active_device_ids();
        let connected_device_id = self.net.active_session_device_id();

        if let Ok(mut sec) = self.security.lock() {
            sec.pairing.ensure_fresh_code();
            sec.pairing.prune();
            if sec.host_ip.is_none() {
                sec.host_ip = detect_lan_ipv4().map(|ip| ip.to_string());
            }
            let mode = sec.store.mode();
            let pairing_code = sec.pairing.code().to_string();
            let code_expires_in_secs = sec.pairing.code_expires_in_secs();
            let host_ip = sec.host_ip.clone();
            let port = sec.udp_port;
            let pair_uri = sec.pairing.pair_uri(host_ip.as_deref(), port);
            let qr_svg = sec.pairing.qr_svg(host_ip.as_deref(), port);
            let pending_approvals = sec.pairing.pending_approvals();
            let trusted_devices = sec.store.list_public(now, &active_ids);
            let connected_device_name = connected_device_id
                .as_deref()
                .and_then(|id| sec.store.get(id))
                .map(|d| d.device_name.clone());

            SecuritySnapshot {
                mode,
                pairing_code,
                code_expires_in_secs,
                pair_uri,
                qr_svg,
                pending_approvals,
                trusted_devices,
                connected_device_id,
                connected_device_name,
            }
        } else {
            SecuritySnapshot {
                mode: SecurityMode::Free,
                pairing_code: String::new(),
                code_expires_in_secs: 0,
                pair_uri: String::new(),
                qr_svg: String::new(),
                pending_approvals: Vec::new(),
                trusted_devices: Vec::new(),
                connected_device_id: None,
                connected_device_name: None,
            }
        }
    }

    pub fn pair_terminal_qr(&self) -> (String, String, String) {
        if let Ok(mut sec) = self.security.lock() {
            sec.pairing.ensure_fresh_code();
            let code = sec.pairing.code().to_string();
            let host = sec.host_ip.clone();
            let port = sec.udp_port;
            let uri = sec.pairing.pair_uri(host.as_deref(), port);
            let qr = sec.pairing.qr_terminal(host.as_deref(), port);
            (code, uri, qr)
        } else {
            (String::new(), String::new(), String::new())
        }
    }

    pub fn snapshot(&self) -> EngineSnapshot {
        self.snapshot
            .lock()
            .map(|s| s.clone())
            .unwrap_or_else(|_| EngineSnapshot {
                target: TargetKind::XboxSeries,
                client_target_hint: None,
                policy: TargetPolicy::FollowClient,
                connected: false,
                client: None,
                packet_rate_hz: 0,
                dropped_packets: 0,
                lightbar: None,
                latest_state: CanonicalState::default(),
            })
    }

    pub fn udp_local_addr(&self) -> SocketAddr {
        self.udp_local_addr
    }

    pub fn tcp_local_addr(&self) -> SocketAddr {
        self.tcp_local_addr
    }

    pub fn shutdown(&mut self) {
        self.running.store(false, Ordering::Relaxed);
        self.net.request_stop();
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for CoreEngine {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[allow(clippy::too_many_arguments)]
fn submit_mapped_state(
    mut raw: CanonicalState,
    last_touch: Option<TouchSample>,
    last_imu: Option<ImuSample>,
    last_paddles: u8,
    imu_updated: bool,
    profile_lock: &Arc<RwLock<MappingProfile>>,
    backend: &mut dyn ControllerBackend,
    mouse_rem_x: &mut f32,
    mouse_rem_y: &mut f32,
) -> CanonicalState {
    raw.touchpad = last_touch;
    raw.imu = last_imu;
    let paddle_bits = ((last_paddles as u32) & 0x0F) << 16;
    raw.buttons = (raw.buttons & 0xFFFF) | paddle_bits;
    if last_touch.map(|t| t.clicked).unwrap_or(false) {
        raw.set_button(CanonicalButton::Capture, true);
    }

    let profile = profile_lock
        .read()
        .map(|p| p.clone())
        .unwrap_or_default();
    let mapped = profile.apply(raw);
    let _ = backend.submit(&mapped);

    if imu_updated && profile.gyro.mode == GyroAimMode::Mouse {
        if let Some((gx, gy)) = compute_gyro_rate(&raw, &profile.gyro) {
            let scale = 0.012 * profile.gyro.sensitivity.clamp(0.1, 6.0);
            *mouse_rem_x += gx * scale;
            *mouse_rem_y += -gy * scale;
            let dx = mouse_rem_x.trunc() as i32;
            let dy = mouse_rem_y.trunc() as i32;
            if dx != 0 || dy != 0 {
                *mouse_rem_x -= dx as f32;
                *mouse_rem_y -= dy as f32;
                inject_mouse_delta(dx, dy);
            }
        }
    }

    mapped
}

#[cfg(windows)]
fn inject_mouse_delta(dx: i32, dy: i32) {
    use winapi::um::winuser::{SendInput, INPUT, INPUT_MOUSE, MOUSEEVENTF_MOVE, MOUSEINPUT};
    let mut input = INPUT {
        type_: INPUT_MOUSE,
        u: unsafe { std::mem::zeroed() },
    };
    unsafe {
        *input.u.mi_mut() = MOUSEINPUT {
            dx,
            dy,
            mouseData: 0,
            dwFlags: MOUSEEVENTF_MOVE,
            time: 0,
            dwExtraInfo: 0,
        };
        SendInput(1, &mut input, std::mem::size_of::<INPUT>() as i32);
    }
}

#[cfg(not(windows))]
fn inject_mouse_delta(_dx: i32, _dy: i32) {}

#[allow(clippy::too_many_arguments)]
fn process_net_event(
    ev: NetEvent,
    net: &Arc<NetHandle>,
    security: &Arc<Mutex<SecurityRuntime>>,
    latest_input: &mut Option<(CanonicalState, ClientAddr)>,
    last_touch: &mut Option<TouchSample>,
    last_paddles: &mut u8,
    ext_updated: &mut bool,
    last_imu: &mut Option<ImuSample>,
    imu_updated: &mut bool,
    timed_out: &mut bool,
    connected_client: &mut Option<ClientAddr>,
    last_hint: &mut Option<TargetKind>,
    pkt_count: &mut u64,
) {
    match ev {
        NetEvent::Input { packet, client } => {
            *latest_input = Some((CanonicalState::from_input_packet(packet), client));
            *timed_out = false;
            *pkt_count += 1;
        }
        NetEvent::Control { packet, client } => {
            *connected_client = Some(client);
            match packet {
                ControlPacket::Handshake { target_hint, .. } => {
                    if let Some(kind) = TargetKind::from_wire_hint(target_hint) {
                        *last_hint = Some(kind);
                    }
                }
                ControlPacket::Touchpad {
                    active,
                    clicked,
                    tracking_id,
                    x,
                    y,
                } => {
                    *last_touch = Some(TouchSample {
                        active,
                        clicked,
                        tracking_id,
                        x,
                        y,
                    });
                    *ext_updated = true;
                }
                ControlPacket::ExtraButtons { paddles } => {
                    *last_paddles = paddles & 0x0F;
                    *ext_updated = true;
                }
                ControlPacket::Imu {
                    gyro_x,
                    gyro_y,
                    gyro_z,
                    accel_x,
                    accel_y,
                    accel_z,
                    ..
                } => {
                    *last_imu = Some(ImuSample {
                        gyro_x,
                        gyro_y,
                        gyro_z,
                        accel_x,
                        accel_y,
                        accel_z,
                    });
                    *imu_updated = true;
                }
                _ => {}
            }
        }
        NetEvent::AuthControl { msg, client } => {
            handle_auth_control(msg, client, net, security);
        }
        NetEvent::ClientAuthenticated { .. } => {}
        NetEvent::ClientConnected(client) => {
            *connected_client = Some(client);
            *timed_out = false;
        }
        NetEvent::ClientTimedOut(_) | NetEvent::ClientDisconnected => {
            *latest_input = None;
            *last_touch = None;
            *last_imu = None;
            *last_paddles = 0;
            *ext_updated = false;
            *imu_updated = false;
            *connected_client = None;
            *timed_out = true;
        }
    }
}

fn free_auth_ok() -> AuthControlMsg {
    AuthControlMsg::AuthResult {
        status: "ok".to_string(),
        mode: "free".to_string(),
        session_id: None,
        duration_label: None,
        expires_at_unix: None,
        reason: None,
    }
}

fn free_pair_mode(pair_id: String) -> AuthControlMsg {
    AuthControlMsg::PairResult {
        pair_id,
        status: "free_mode".to_string(),
        session_id: None,
        duration_label: None,
        expires_at_unix: None,
        server_proof_hex: None,
        reason: Some("PC is in Free mode; connecting without pairing".to_string()),
    }
}

fn handle_auth_control(
    msg: AuthControlMsg,
    client: ClientAddr,
    net: &Arc<NetHandle>,
    security: &Arc<Mutex<SecurityRuntime>>,
) {
    let now = now_unix_secs();
    let mono_now = Instant::now();
    let reply: Option<AuthControlMsg> = {
        let Ok(mut sec) = security.lock() else {
            return;
        };
        sec.pending_auth
            .retain(|_, v| mono_now.saturating_duration_since(v.created_at) <= Duration::from_secs(60));

        match msg {
            AuthControlMsg::AuthHello {
                device_id,
                device_name,
                client_nonce_hex,
            } => {
                if sec.store.mode() == SecurityMode::Free {
                    Some(free_auth_ok())
                } else if validate_device_id(&device_id).is_err() {
                    Some(AuthControlMsg::AuthChallenge {
                        mode: "encrypted".to_string(),
                        status: "pair_required".to_string(),
                        server_nonce_hex: None,
                        server_proof_hex: None,
                        reason: Some("Invalid device id".to_string()),
                    })
                } else {
                    let safe_name = sanitize_device_name(&device_name);
                    let allowed = sec
                        .store
                        .get_allowed(&device_id, now)
                        .and_then(|d| {
                            d.key_bytes()
                                .ok()
                                .map(|key| (key, d.duration, d.expires_at_unix))
                        });

                    if let (Some((key, duration, expires_at_unix)), Ok(client_nonce)) =
                        (allowed, hex_decode(&client_nonce_hex))
                    {
                        if client_nonce.len() < 8 || client_nonce.len() > 64 {
                            Some(AuthControlMsg::AuthChallenge {
                                mode: "encrypted".to_string(),
                                status: "pair_required".to_string(),
                                server_nonce_hex: None,
                                server_proof_hex: None,
                                reason: Some("Invalid client nonce".to_string()),
                            })
                        } else {
                            if sec.pending_auth.len() >= MAX_PENDING_AUTH
                                && !sec.pending_auth.contains_key(&device_id)
                            {
                                if let Some(oldest_id) = sec
                                    .pending_auth
                                    .iter()
                                    .min_by_key(|(_, v)| v.created_at)
                                    .map(|(k, _)| k.clone())
                                {
                                    sec.pending_auth.remove(&oldest_id);
                                }
                            }
                            let server_nonce = random_nonce_16();
                            let server_proof =
                                compute_auth_hmac(&key, b"glasspad-srv", &client_nonce, &server_nonce);
                            sec.pending_auth.insert(
                                device_id,
                                PendingAuthChallenge {
                                    device_name: safe_name,
                                    key,
                                    duration,
                                    expires_at_unix,
                                    client_nonce,
                                    server_nonce,
                                    created_at: mono_now,
                                },
                            );
                            Some(AuthControlMsg::AuthChallenge {
                                mode: "encrypted".to_string(),
                                status: "verify".to_string(),
                                server_nonce_hex: Some(hex_encode(&server_nonce)),
                                server_proof_hex: Some(hex_encode(&server_proof)),
                                reason: None,
                            })
                        }
                    } else {
                        let reason = match sec.store.get(&device_id) {
                            Some(d) if !d.enabled => "Device trust disabled on PC",
                            Some(d) if d.is_expired_at(now) => "Device trust expired",
                            _ => "Pairing required",
                        };
                        Some(AuthControlMsg::AuthChallenge {
                            mode: "encrypted".to_string(),
                            status: "pair_required".to_string(),
                            server_nonce_hex: None,
                            server_proof_hex: None,
                            reason: Some(reason.to_string()),
                        })
                    }
                }
            }
            AuthControlMsg::AuthVerify {
                device_id,
                proof_hex,
            } => {
                if sec.store.mode() == SecurityMode::Free {
                    Some(free_auth_ok())
                } else {
                    let pending = sec.pending_auth.remove(&device_id);
                    let proof_bytes = hex_decode(&proof_hex);
                    match (pending, proof_bytes) {
                        (Some(entry), Ok(proof))
                            if verify_auth_hmac(
                                &entry.key,
                                b"glasspad-cli",
                                &entry.client_nonce,
                                &entry.server_nonce,
                                &proof,
                            ) && sec.store.get_allowed(&device_id, now).is_some() =>
                        {
                            let _ = sec.store.touch_last_seen(
                                &device_id,
                                Some(client.addr.ip().to_string()),
                                now,
                            );
                            let session_id = random_session_id();
                            let cipher = SessionCipher::new(
                                session_id,
                                device_id,
                                entry.device_name,
                                entry.key,
                                entry.duration,
                                entry.expires_at_unix,
                            );
                            net.install_session_for_client(cipher, Some(client));
                            Some(AuthControlMsg::AuthResult {
                                status: "ok".to_string(),
                                mode: "encrypted".to_string(),
                                session_id: Some(session_id),
                                duration_label: Some(entry.duration.label()),
                                expires_at_unix: entry.expires_at_unix,
                                reason: None,
                            })
                        }
                        _ => Some(AuthControlMsg::AuthResult {
                            status: "pair_required".to_string(),
                            mode: "encrypted".to_string(),
                            session_id: None,
                            duration_label: None,
                            expires_at_unix: None,
                            reason: Some("Authentication failed; please pair again".to_string()),
                        }),
                    }
                }
            }
            AuthControlMsg::PairInit {
                device_id,
                device_name,
                client_pub_hex,
                client_nonce_hex,
            } => {
                if sec.store.mode() == SecurityMode::Free {
                    Some(free_pair_mode(String::new()))
                } else {
                    match sec.pairing.begin_pair_at(
                        device_id,
                        device_name,
                        &client_pub_hex,
                        &client_nonce_hex,
                        client.addr,
                        client.transport == TransportKind::Tcp,
                        mono_now,
                    ) {
                        Ok((pair_id, server_pub_hex, server_nonce_hex)) => {
                            Some(AuthControlMsg::PairChallenge {
                                pair_id,
                                server_pub_hex,
                                server_nonce_hex,
                            })
                        }
                        Err(err) => Some(AuthControlMsg::PairResult {
                            pair_id: String::new(),
                            status: "error".to_string(),
                            session_id: None,
                            duration_label: None,
                            expires_at_unix: None,
                            server_proof_hex: None,
                            reason: Some(err.to_string()),
                        }),
                    }
                }
            }
            AuthControlMsg::PairVerify { pair_id, proof_hex } => {
                if sec.store.mode() == SecurityMode::Free {
                    Some(free_pair_mode(pair_id))
                } else {
                    match sec.pairing.verify_pair_code_at(
                        &pair_id,
                        &proof_hex,
                        client.addr.ip(),
                        mono_now,
                    ) {
                        Ok(PairVerifyOutcome::Verified { server_proof_hex }) => {
                            Some(AuthControlMsg::PairResult {
                                pair_id,
                                status: "pending_approval".to_string(),
                                session_id: None,
                                duration_label: None,
                                expires_at_unix: None,
                                server_proof_hex: Some(server_proof_hex),
                                reason: None,
                            })
                        }
                        Ok(PairVerifyOutcome::BadCode {
                            pair_invalidated,
                            attempts_remaining,
                            cooldown_secs,
                            ..
                        }) => {
                            let reason = if let Some(secs) = cooldown_secs {
                                format!(
                                    "Too many failed pairing attempts; code rotated. Try again in {secs}s."
                                )
                            } else if pair_invalidated {
                                "Too many invalid attempts; pairing code rotated.".to_string()
                            } else {
                                format!(
                                    "Invalid or expired pairing code ({attempts_remaining} attempts left)"
                                )
                            };
                            Some(AuthControlMsg::PairResult {
                                pair_id,
                                status: "bad_code".to_string(),
                                session_id: None,
                                duration_label: None,
                                expires_at_unix: None,
                                server_proof_hex: None,
                                reason: Some(reason),
                            })
                        }
                        Ok(PairVerifyOutcome::RateLimited { retry_after_secs }) => {
                            Some(AuthControlMsg::PairResult {
                                pair_id,
                                status: "error".to_string(),
                                session_id: None,
                                duration_label: None,
                                expires_at_unix: None,
                                server_proof_hex: None,
                                reason: Some(format!(
                                    "Too many failed pairing attempts; try again in {retry_after_secs}s."
                                )),
                            })
                        }
                        Ok(PairVerifyOutcome::ExpiredOrUnknown) => Some(AuthControlMsg::PairResult {
                            pair_id,
                            status: "expired".to_string(),
                            session_id: None,
                            duration_label: None,
                            expires_at_unix: None,
                            server_proof_hex: None,
                            reason: Some(
                                "Pairing session expired or invalidated; please start pairing again"
                                    .to_string(),
                            ),
                        }),
                        Err(err) => Some(AuthControlMsg::PairResult {
                            pair_id,
                            status: "error".to_string(),
                            session_id: None,
                            duration_label: None,
                            expires_at_unix: None,
                            server_proof_hex: None,
                            reason: Some(err.to_string()),
                        }),
                    }
                }
            }
            AuthControlMsg::PairPoll { pair_id } => {
                if sec.store.mode() == SecurityMode::Free {
                    Some(free_pair_mode(pair_id))
                } else {
                    match sec.pairing.poll_status_at(&pair_id, mono_now) {
                        Some(PairPollResolution::PendingApproval { server_proof_hex }) => {
                            Some(AuthControlMsg::PairResult {
                                pair_id,
                                status: "pending_approval".to_string(),
                                session_id: None,
                                duration_label: None,
                                expires_at_unix: None,
                                server_proof_hex: Some(server_proof_hex),
                                reason: None,
                            })
                        }
                        Some(PairPollResolution::Approved {
                            session_id,
                            duration,
                            expires_at_unix,
                            server_proof_hex,
                        }) => Some(AuthControlMsg::PairResult {
                            pair_id,
                            status: "approved".to_string(),
                            session_id: Some(session_id),
                            duration_label: Some(duration.label()),
                            expires_at_unix,
                            server_proof_hex: Some(server_proof_hex),
                            reason: None,
                        }),
                        Some(PairPollResolution::Denied) => Some(AuthControlMsg::PairResult {
                            pair_id,
                            status: "denied".to_string(),
                            session_id: None,
                            duration_label: None,
                            expires_at_unix: None,
                            server_proof_hex: None,
                            reason: Some("Connection denied on PC".to_string()),
                        }),
                        None => Some(AuthControlMsg::PairResult {
                            pair_id,
                            status: "expired".to_string(),
                            session_id: None,
                            duration_label: None,
                            expires_at_unix: None,
                            server_proof_hex: None,
                            reason: Some("Pairing request expired".to_string()),
                        }),
                    }
                }
            }
            _ => None,
        }
    };

    if let Some(msg) = reply {
        if let Ok(bytes) = encode_auth_frame(&msg) {
            net.send_to_client(client, &bytes);
        }
    }
}

fn update_rate_if_due(
    snapshot: &Arc<Mutex<EngineSnapshot>>,
    net: &NetHandle,
    pkt_count: &mut u64,
    rate_tick: &mut Instant,
) {
    let elapsed = rate_tick.elapsed();
    if elapsed >= Duration::from_millis(500) {
        let hz = ((*pkt_count as f64) / elapsed.as_secs_f64()).round() as u64;
        if let Ok(mut snap) = snapshot.lock() {
            snap.packet_rate_hz = hz;
            snap.dropped_packets = net.dropped_packets();
            snap.lightbar = net.last_lightbar();
        }
        *pkt_count = 0;
        *rate_tick = Instant::now();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::mock::MockBackend;
    use crate::input::CanonicalButton;
    use crate::protocol::{encode_handshake, parse_auth_frame, InputPacket, RUMBLE_MAGIC};
    use crate::security::{
        decrypt_with_key, encrypt_with_key, parse_encrypted_header, spake2_client_finish,
        spake2_client_start, DIR_PC_TO_PHONE, DIR_PHONE_TO_PC, ENC_HEADER_LEN,
    };
    use std::io::{Read, Write};
    use std::net::{TcpStream, UdpSocket};

    #[test]
    fn end_to_end_udp_mapping_feedback_and_autocenter() {
        let net_cfg = NetConfig {
            udp_bind: SocketAddr::from(([127, 0, 0, 1], 0)),
            tcp_bind: SocketAddr::from(([127, 0, 0, 1], 0)),
            discovery_port: None,
            idle_timeout: Duration::from_millis(200),
        };
        let (net, event_rx) = NetHandle::start(net_cfg).expect("bind test sockets");
        let feedback_tx = net.feedback_sender();
        let udp_addr = net.udp_local_addr();

        let mock = MockBackend::new(TargetKind::XboxSeries);
        let mock_probe = mock.clone();
        let engine = CoreEngine::start_with_parts(
            net,
            event_rx,
            Box::new(mock),
            MappingProfile::nintendo_swap(),
        );

        let phone = UdpSocket::bind("127.0.0.1:0").expect("phone socket");
        phone.set_read_timeout(Some(Duration::from_secs(1))).unwrap();

        let pkt = InputPacket {
            buttons: CanonicalButton::South.mask() as u16,
            lx: 32767,
            ly: 0,
            rx: 0,
            ry: 0,
            l2: 180,
            r2: 0,
            sequence: 1,
        };
        phone.send_to(&pkt.to_bytes(), udp_addr).expect("send udp");

        thread::sleep(Duration::from_millis(60));
        let last = mock_probe.last_state().expect("backend received state");
        assert!(last.is_pressed(CanonicalButton::East));
        assert!(!last.is_pressed(CanonicalButton::South));
        assert_eq!(last.lx, 32767);

        feedback_tx
            .send(FeedbackEvent::Rumble {
                large_motor: 210,
                small_motor: 95,
            })
            .unwrap();
        let mut rbuf = [0u8; 8];
        let (n, _) = phone.recv_from(&mut rbuf).expect("receive rumble");
        assert_eq!(n, 4);
        assert_eq!(&rbuf[..4], &[RUMBLE_MAGIC[0], RUMBLE_MAGIC[1], 210, 95]);

        thread::sleep(Duration::from_millis(320));
        let centered = mock_probe.last_state().expect("auto-centered state");
        assert_eq!(centered, CanonicalState::default());

        drop(engine);
        assert!(mock_probe.is_unplugged());
    }

    #[test]
    fn end_to_end_tcp_adb_handshake_auto_switches_target_and_streams_rumble() {
        let net_cfg = NetConfig {
            udp_bind: SocketAddr::from(([127, 0, 0, 1], 0)),
            tcp_bind: SocketAddr::from(([127, 0, 0, 1], 0)),
            discovery_port: None,
            idle_timeout: Duration::from_secs(2),
        };
        let (net, event_rx) = NetHandle::start(net_cfg).expect("bind test sockets");
        let feedback_tx = net.feedback_sender();
        let tcp_addr = net.tcp_local_addr();

        let factory: BackendFactory = Arc::new(|kind, _tx| Ok(Box::new(MockBackend::new(kind))));
        let initial = Box::new(MockBackend::new(TargetKind::XboxSeries));
        let engine = CoreEngine::start_with_factory(
            net,
            event_rx,
            initial,
            Some(factory),
            TargetPolicy::FollowClient,
            MappingProfile::default(),
        );

        let mut tcp = TcpStream::connect(tcp_addr).expect("connect tcp");
        tcp.set_nodelay(true).unwrap();
        tcp.set_read_timeout(Some(Duration::from_secs(1))).unwrap();

        let hs = encode_handshake(2, 0);
        tcp.write_all(&hs).unwrap();

        let pkt = InputPacket {
            buttons: CanonicalButton::North.mask() as u16,
            lx: 0,
            ly: -32768,
            rx: 0,
            ry: 0,
            l2: 0,
            r2: 255,
            sequence: 10,
        };
        tcp.write_all(&pkt.to_bytes()).unwrap();
        thread::sleep(Duration::from_millis(80));

        let snap = engine.snapshot();
        assert_eq!(snap.target, TargetKind::DualShock4);
        assert_eq!(snap.client_target_hint, Some(TargetKind::DualShock4));
        assert!(snap.latest_state.is_pressed(CanonicalButton::North));
        assert_eq!(snap.latest_state.rt, 255);

        engine.set_target_policy(TargetPolicy::Fixed(TargetKind::XboxSeries));
        thread::sleep(Duration::from_millis(60));
        assert_eq!(engine.snapshot().target, TargetKind::XboxSeries);

        feedback_tx
            .send(FeedbackEvent::Rumble {
                large_motor: 120,
                small_motor: 45,
            })
            .unwrap();
        let mut rbuf = [0u8; 4];
        tcp.read_exact(&mut rbuf).expect("read tcp rumble");
        assert_eq!(rbuf, [RUMBLE_MAGIC[0], RUMBLE_MAGIC[1], 120, 45]);

        drop(engine);
    }

    #[test]
    fn encrypted_mode_blocks_unauthenticated_pairs_and_enforces_once_and_always() {
        let trust_file = std::env::temp_dir().join(format!(
            "glasspad_engine_sec_test_{}.json",
            random_session_id()
        ));
        let net_cfg = NetConfig {
            udp_bind: SocketAddr::from(([127, 0, 0, 1], 0)),
            tcp_bind: SocketAddr::from(([127, 0, 0, 1], 0)),
            discovery_port: None,
            idle_timeout: Duration::from_millis(200),
        };
        let (net, event_rx) = NetHandle::start(net_cfg).expect("bind");
        let feedback_tx = net.feedback_sender();
        let udp_addr = net.udp_local_addr();
        let mock = MockBackend::new(TargetKind::XboxSeries);
        let mock_probe = mock.clone();
        let engine = CoreEngine::start_with_factory_and_trust(
            net,
            event_rx,
            Box::new(mock),
            None,
            TargetPolicy::Fixed(TargetKind::XboxSeries),
            MappingProfile::default(),
            trust_file.clone(),
        );
        engine.set_security_mode(SecurityMode::Encrypted).unwrap();

        let phone = UdpSocket::bind("127.0.0.1:0").unwrap();
        phone.set_read_timeout(Some(Duration::from_secs(1))).unwrap();

        // 1. Plain unencrypted DS packet must be dropped in Encrypted mode
        let rogue_pkt = InputPacket {
            buttons: CanonicalButton::South.mask() as u16,
            sequence: 1,
            ..Default::default()
        };
        phone.send_to(&rogue_pkt.to_bytes(), udp_addr).unwrap();
        thread::sleep(Duration::from_millis(60));
        assert!(mock_probe.last_state().is_none());

        // Drain any unauthenticated disconnect notification sent by PC
        let mut drain_buf = [0u8; 2048];
        phone.set_read_timeout(Some(Duration::from_millis(50))).unwrap();
        while phone.recv_from(&mut drain_buf).is_ok() {}
        phone.set_read_timeout(Some(Duration::from_secs(1))).unwrap();

        // 2. Pair using SPAKE2 + 6-digit code
        let mut rbuf = [0u8; 2048];
        let sec_snap = engine.security_snapshot();
        let (x, client_pub_bytes) = spake2_client_start(&sec_snap.pairing_code);
        let client_pub_hex = hex_encode(&client_pub_bytes);
        let client_nonce = random_nonce_16();

        let init = encode_auth_frame(&AuthControlMsg::PairInit {
            device_id: "phone-abc".into(),
            device_name: "IQOO\x1b[31m\n Test".into(),
            client_pub_hex,
            client_nonce_hex: hex_encode(&client_nonce),
        })
        .unwrap();
        phone.send_to(&init, udp_addr).unwrap();

        let (n, _) = phone.recv_from(&mut rbuf).unwrap();
        let AuthControlMsg::PairChallenge {
            pair_id,
            server_pub_hex,
            server_nonce_hex,
        } = parse_auth_frame(&rbuf[..n]).unwrap()
        else {
            panic!("expected PairChallenge");
        };

        let srv_pub = hex_decode(&server_pub_hex).unwrap();
        let srv_nonce = hex_decode(&server_nonce_hex).unwrap();
        let cli_out = spake2_client_finish(
            &sec_snap.pairing_code,
            &x,
            &client_pub_bytes,
            &srv_pub,
            "phone-abc",
            "IQOO\x1b[31m\n Test",
            &client_nonce,
            &srv_nonce,
        )
        .unwrap();
        let session_key = cli_out.session_key;

        let verify = encode_auth_frame(&AuthControlMsg::PairVerify {
            pair_id: pair_id.clone(),
            proof_hex: hex_encode(&cli_out.client_proof),
        })
        .unwrap();
        phone.send_to(&verify, udp_addr).unwrap();

        let (n, _) = phone.recv_from(&mut rbuf).unwrap();
        assert!(matches!(
            parse_auth_frame(&rbuf[..n]).unwrap(),
            AuthControlMsg::PairResult {
                status,
                server_proof_hex: Some(sp),
                ..
            } if status == "pending_approval" && sp == hex_encode(&cli_out.expected_server_proof)
        ));
        let approvals = engine.security_snapshot().pending_approvals;
        assert_eq!(approvals.len(), 1);
        assert_eq!(approvals[0].device_name, "IQOO Test");

        // 3. Approve as Once -> client receives approved + can send encrypted DS + receive encrypted rumble
        assert!(engine
            .approve_pending_device(&pair_id, TrustDuration::Once)
            .unwrap());
        let (n, _) = phone.recv_from(&mut rbuf).unwrap();
        let AuthControlMsg::PairResult {
            status,
            session_id,
            server_proof_hex,
            ..
        } = parse_auth_frame(&rbuf[..n]).unwrap()
        else {
            panic!("expected approved PairResult");
        };
        assert_eq!(status, "approved");
        assert_eq!(
            server_proof_hex.as_deref(),
            Some(hex_encode(&cli_out.expected_server_proof).as_str())
        );
        let sid = session_id.unwrap();

        let ds = InputPacket {
            buttons: CanonicalButton::West.mask() as u16,
            sequence: 1,
            ..Default::default()
        };
        let enc_ds = encrypt_with_key(&session_key, sid, 1, DIR_PHONE_TO_PC, &ds.to_bytes()).unwrap();
        phone.send_to(&enc_ds, udp_addr).unwrap();
        thread::sleep(Duration::from_millis(60));
        assert!(mock_probe.last_state().unwrap().is_pressed(CanonicalButton::West));

        // Verify encrypted rumble arrives
        feedback_tx
            .send(FeedbackEvent::Rumble {
                large_motor: 180,
                small_motor: 77,
            })
            .unwrap();
        let (n, _) = phone.recv_from(&mut rbuf).unwrap();
        let hdr = parse_encrypted_header(&rbuf[..n]).unwrap();
        assert_eq!(hdr.session_id, sid);
        let pt = decrypt_with_key(
            &session_key,
            sid,
            hdr.counter,
            DIR_PC_TO_PHONE,
            &rbuf[..ENC_HEADER_LEN],
            &rbuf[ENC_HEADER_LEN..ENC_HEADER_LEN + hdr.cipher_len],
        )
        .unwrap();
        assert_eq!(pt, &[RUMBLE_MAGIC[0], RUMBLE_MAGIC[1], 180, 77]);

        // Wait for idle_timeout -> Once session wiped! Re-sending with sid should fail AuthHello
        thread::sleep(Duration::from_millis(320));
        let hello = encode_auth_frame(&AuthControlMsg::AuthHello {
            device_id: "phone-abc".into(),
            device_name: "IQOO Test".into(),
            client_nonce_hex: hex_encode(&random_nonce_16()),
        })
        .unwrap();
        phone.send_to(&hello, udp_addr).unwrap();
        let (n, _) = phone.recv_from(&mut rbuf).unwrap();
        assert!(matches!(
            parse_auth_frame(&rbuf[..n]).unwrap(),
            AuthControlMsg::AuthChallenge { status, .. } if status == "pair_required"
        ));

        drop(engine);
        let _ = std::fs::remove_file(trust_file);
    }

    #[test]
    fn switching_free_to_encrypted_disconnects_active_udp_and_tcp_clients_and_centers_backend() {
        let trust_file = std::env::temp_dir().join(format!(
            "glasspad_mode_switch_test_{}.json",
            random_session_id()
        ));
        let net_cfg = NetConfig {
            udp_bind: SocketAddr::from(([127, 0, 0, 1], 0)),
            tcp_bind: SocketAddr::from(([127, 0, 0, 1], 0)),
            discovery_port: None,
            idle_timeout: Duration::from_secs(5),
        };
        let (net, event_rx) = NetHandle::start(net_cfg).expect("bind");
        let udp_addr = net.udp_local_addr();
        let tcp_addr = net.tcp_local_addr();
        let mock = MockBackend::new(TargetKind::XboxSeries);
        let mock_probe = mock.clone();
        let engine = CoreEngine::start_with_factory_and_trust(
            net,
            event_rx,
            Box::new(mock),
            None,
            TargetPolicy::Fixed(TargetKind::XboxSeries),
            MappingProfile::default(),
            trust_file.clone(),
        );

        // 1. Connect UDP phone in Free mode holding button South and stick full right
        let phone_udp = UdpSocket::bind("127.0.0.1:0").unwrap();
        phone_udp
            .set_read_timeout(Some(Duration::from_secs(1)))
            .unwrap();
        let pkt = InputPacket {
            buttons: CanonicalButton::South.mask() as u16,
            lx: 32767,
            sequence: 1,
            ..Default::default()
        };
        phone_udp.send_to(&pkt.to_bytes(), udp_addr).unwrap();
        thread::sleep(Duration::from_millis(60));
        assert!(engine.snapshot().connected);
        assert!(mock_probe.last_state().unwrap().is_pressed(CanonicalButton::South));

        // Switch PC from Free -> Encrypted! Active UDP client MUST disconnect,
        // receive disconnect notification, and virtual controller must reset to neutral.
        engine.set_security_mode(SecurityMode::Encrypted).unwrap();
        thread::sleep(Duration::from_millis(80));

        let snap = engine.snapshot();
        assert!(!snap.connected);
        assert!(snap.client.is_none());
        assert_eq!(snap.latest_state, CanonicalState::default());
        assert_eq!(mock_probe.last_state().unwrap(), CanonicalState::default());

        let mut ubuf = [0u8; 1024];
        let (un, _) = phone_udp.recv_from(&mut ubuf).unwrap();
        assert!(matches!(
            parse_auth_frame(&ubuf[..un]).unwrap(),
            AuthControlMsg::AuthResult { status, mode, .. } if status == "disconnected" && mode == "encrypted"
        ));
        phone_udp
            .set_read_timeout(Some(Duration::from_millis(40)))
            .unwrap();
        while phone_udp.recv_from(&mut ubuf).is_ok() {}
        phone_udp
            .set_read_timeout(Some(Duration::from_secs(1)))
            .unwrap();

        // 2. Switch back to Free, connect a TCP client holding East, then switch Free -> Encrypted!
        engine.set_security_mode(SecurityMode::Free).unwrap();
        let mut phone_tcp = TcpStream::connect(tcp_addr).unwrap();
        phone_tcp.set_nodelay(true).unwrap();
        phone_tcp
            .set_read_timeout(Some(Duration::from_secs(1)))
            .unwrap();
        let hello = encode_auth_frame(&AuthControlMsg::AuthHello {
            device_id: "tcp-free-1".into(),
            device_name: "USB Phone".into(),
            client_nonce_hex: hex_encode(&random_nonce_16()),
        })
        .unwrap();
        phone_tcp.write_all(&hello).unwrap();
        let mut tbuf = [0u8; 1024];
        let tn = phone_tcp.read(&mut tbuf).unwrap();
        assert!(matches!(
            parse_auth_frame(&tbuf[..tn]).unwrap(),
            AuthControlMsg::AuthResult { status, mode, .. } if status == "ok" && mode == "free"
        ));
        let pkt_tcp = InputPacket {
            buttons: CanonicalButton::East.mask() as u16,
            lx: -20000,
            sequence: 1,
            ..Default::default()
        };
        phone_tcp.write_all(&pkt_tcp.to_bytes()).unwrap();
        thread::sleep(Duration::from_millis(60));
        assert!(engine.snapshot().connected);
        assert!(mock_probe.last_state().unwrap().is_pressed(CanonicalButton::East));

        // Switch Free -> Encrypted again -> TCP client disconnects, receives notice, hits EOF, backend neutral!
        engine.set_security_mode(SecurityMode::Encrypted).unwrap();
        thread::sleep(Duration::from_millis(80));

        let snap2 = engine.snapshot();
        assert!(!snap2.connected);
        assert!(snap2.client.is_none());
        assert_eq!(snap2.latest_state, CanonicalState::default());
        assert_eq!(mock_probe.last_state().unwrap(), CanonicalState::default());

        let mut tcp_saw_disconnect = false;
        let mut tcp_saw_eof = false;
        for _ in 0..4 {
            match phone_tcp.read(&mut tbuf) {
                Ok(0) => {
                    tcp_saw_eof = true;
                    break;
                }
                Ok(n) => {
                    if let Ok(AuthControlMsg::AuthResult { status, mode, .. }) =
                        parse_auth_frame(&tbuf[..n])
                    {
                        if status == "disconnected" && mode == "encrypted" {
                            tcp_saw_disconnect = true;
                        }
                    }
                }
                Err(_) => {
                    tcp_saw_eof = true;
                    break;
                }
            }
        }
        assert!(tcp_saw_disconnect, "expected TCP disconnect auth frame");
        assert!(tcp_saw_eof, "expected TCP connection to be closed by PC");

        // 3. Also test Encrypted -> Free mode switch disconnects an active encrypted session
        //    and tombstones the session so delayed/subsequent encrypted frames receive an
        //    encrypted disconnect frame rather than being silently dropped.
        let code = engine.security_snapshot().pairing_code;
        let (x, pa) = spake2_client_start(&code);
        let cnonce = random_nonce_16();
        let init = encode_auth_frame(&AuthControlMsg::PairInit {
            device_id: "phone-enc-switch".into(),
            device_name: "Pixel".into(),
            client_pub_hex: hex_encode(&pa),
            client_nonce_hex: hex_encode(&cnonce),
        })
        .unwrap();
        phone_udp.send_to(&init, udp_addr).unwrap();
        let (un, _) = phone_udp.recv_from(&mut ubuf).unwrap();
        let AuthControlMsg::PairChallenge {
            pair_id,
            server_pub_hex,
            server_nonce_hex,
        } = parse_auth_frame(&ubuf[..un]).unwrap()
        else {
            panic!("expected PairChallenge");
        };
        let cli = spake2_client_finish(
            &code,
            &x,
            &pa,
            &hex_decode(&server_pub_hex).unwrap(),
            "phone-enc-switch",
            "Pixel",
            &cnonce,
            &hex_decode(&server_nonce_hex).unwrap(),
        )
        .unwrap();
        let verify = encode_auth_frame(&AuthControlMsg::PairVerify {
            pair_id: pair_id.clone(),
            proof_hex: hex_encode(&cli.client_proof),
        })
        .unwrap();
        phone_udp.send_to(&verify, udp_addr).unwrap();
        let (un, _) = phone_udp.recv_from(&mut ubuf).unwrap();
        assert!(matches!(
            parse_auth_frame(&ubuf[..un]).unwrap(),
            AuthControlMsg::PairResult { status, .. } if status == "pending_approval"
        ));
        engine
            .approve_pending_device(&pair_id, TrustDuration::Always)
            .unwrap();
        let (un, _) = phone_udp.recv_from(&mut ubuf).unwrap();
        let AuthControlMsg::PairResult { session_id, .. } = parse_auth_frame(&ubuf[..un]).unwrap()
        else {
            panic!("expected approved PairResult");
        };
        let sid = session_id.unwrap();
        let enc_ds = encrypt_with_key(
            &cli.session_key,
            sid,
            1,
            DIR_PHONE_TO_PC,
            &InputPacket {
                buttons: CanonicalButton::North.mask() as u16,
                sequence: 1,
                ..Default::default()
            }
            .to_bytes(),
        )
        .unwrap();
        phone_udp.send_to(&enc_ds, udp_addr).unwrap();
        thread::sleep(Duration::from_millis(60));
        assert!(engine.snapshot().connected);
        assert!(mock_probe.last_state().unwrap().is_pressed(CanonicalButton::North));

        engine.set_security_mode(SecurityMode::Free).unwrap();
        thread::sleep(Duration::from_millis(80));
        assert!(!engine.snapshot().connected);
        assert_eq!(mock_probe.last_state().unwrap(), CanonicalState::default());

        // Drain initial encrypted disconnect notices.
        phone_udp
            .set_read_timeout(Some(Duration::from_millis(120)))
            .unwrap();
        let mut saw_enc_disc = false;
        while let Ok((n, _)) = phone_udp.recv_from(&mut ubuf) {
            if let Ok(hdr) = parse_encrypted_header(&ubuf[..n]) {
                if let Ok(pt) = decrypt_with_key(
                    &cli.session_key,
                    sid,
                    hdr.counter,
                    DIR_PC_TO_PHONE,
                    &ubuf[..ENC_HEADER_LEN],
                    &ubuf[ENC_HEADER_LEN..ENC_HEADER_LEN + hdr.cipher_len],
                ) {
                    if matches!(
                        parse_auth_frame(&pt),
                        Ok(AuthControlMsg::AuthResult { status, mode, .. }) if status == "disconnected" && mode == "free"
                    ) {
                        saw_enc_disc = true;
                    }
                }
            }
        }
        assert!(saw_enc_disc, "expected encrypted disconnect notice on Encrypted->Free switch");

        // Even after missing/draining initial notices, sending another stale GE frame still gets
        // an encrypted disconnect notice via tombstone and does NOT actuate inputs.
        thread::sleep(Duration::from_millis(520));
        let enc_ds2 = encrypt_with_key(
            &cli.session_key,
            sid,
            2,
            DIR_PHONE_TO_PC,
            &InputPacket {
                buttons: CanonicalButton::South.mask() as u16,
                sequence: 2,
                ..Default::default()
            }
            .to_bytes(),
        )
        .unwrap();
        phone_udp.send_to(&enc_ds2, udp_addr).unwrap();
        phone_udp
            .set_read_timeout(Some(Duration::from_secs(1)))
            .unwrap();
        let (n, _) = phone_udp.recv_from(&mut ubuf).unwrap();
        let hdr = parse_encrypted_header(&ubuf[..n]).unwrap();
        let pt = decrypt_with_key(
            &cli.session_key,
            sid,
            hdr.counter,
            DIR_PC_TO_PHONE,
            &ubuf[..ENC_HEADER_LEN],
            &ubuf[ENC_HEADER_LEN..ENC_HEADER_LEN + hdr.cipher_len],
        )
        .unwrap();
        assert!(matches!(
            parse_auth_frame(&pt),
            Ok(AuthControlMsg::AuthResult { status, mode, .. }) if status == "disconnected" && mode == "free"
        ));
        assert_eq!(mock_probe.last_state().unwrap(), CanonicalState::default());

        drop(engine);
        let _ = std::fs::remove_file(trust_file);
    }

    #[test]
    fn free_mode_is_default_and_never_prompts_pairing() {
        let trust_file = std::env::temp_dir().join(format!(
            "glasspad_free_mode_test_{}.json",
            random_session_id()
        ));
        let net_cfg = NetConfig {
            udp_bind: SocketAddr::from(([127, 0, 0, 1], 0)),
            tcp_bind: SocketAddr::from(([127, 0, 0, 1], 0)),
            discovery_port: Some(0),
            idle_timeout: Duration::from_millis(250),
        };
        let (net, event_rx) = NetHandle::start(net_cfg).expect("bind");
        let udp_addr = net.udp_local_addr();
        let tcp_addr = net.tcp_local_addr();
        let mock = MockBackend::new(TargetKind::DualShock4);
        let mock_probe = mock.clone();
        let engine = CoreEngine::start_with_factory_and_trust(
            net,
            event_rx,
            Box::new(mock),
            None,
            TargetPolicy::FollowClient,
            MappingProfile::default(),
            trust_file.clone(),
        );

        assert_eq!(engine.security_snapshot().mode, SecurityMode::Free);

        // UDP AuthHello in Free mode must return status="ok", mode="free" without pairing
        let phone = UdpSocket::bind("127.0.0.1:0").unwrap();
        phone.set_read_timeout(Some(Duration::from_secs(1))).unwrap();
        let hello = encode_auth_frame(&AuthControlMsg::AuthHello {
            device_id: "phone-free-1".into(),
            device_name: "Pixel Free".into(),
            client_nonce_hex: hex_encode(&random_nonce_16()),
        })
        .unwrap();
        phone.send_to(&hello, udp_addr).unwrap();

        let mut rbuf = [0u8; 2048];
        let (n, _) = phone.recv_from(&mut rbuf).unwrap();
        assert!(matches!(
            parse_auth_frame(&rbuf[..n]).unwrap(),
            AuthControlMsg::AuthResult { status, mode, .. } if status == "ok" && mode == "free"
        ));

        // Even if client mistakenly sends PairInit while host is Free, host replies free_mode
        let pair_init = encode_auth_frame(&AuthControlMsg::PairInit {
            device_id: "phone-free-1".into(),
            device_name: "Pixel Free".into(),
            client_pub_hex: "04".repeat(32),
            client_nonce_hex: hex_encode(&random_nonce_16()),
        })
        .unwrap();
        phone.send_to(&pair_init, udp_addr).unwrap();
        let (n, _) = phone.recv_from(&mut rbuf).unwrap();
        assert!(matches!(
            parse_auth_frame(&rbuf[..n]).unwrap(),
            AuthControlMsg::PairResult { status, .. } if status == "free_mode"
        ));

        // Plain input works immediately after Free AuthHello
        let ds = InputPacket {
            buttons: CanonicalButton::South.mask() as u16,
            sequence: 1,
            ..Default::default()
        };
        phone.send_to(&ds.to_bytes(), udp_addr).unwrap();
        thread::sleep(Duration::from_millis(60));
        assert!(mock_probe.last_state().unwrap().is_pressed(CanonicalButton::South));

        // TCP AuthHello also returns Free ok, and switching Encrypted -> Free clears pending state cleanly
        let mut tcp = TcpStream::connect(tcp_addr).unwrap();
        tcp.set_nodelay(true).unwrap();
        tcp.set_read_timeout(Some(Duration::from_secs(1))).unwrap();
        tcp.write_all(&hello).unwrap();
        let mut tbuf = [0u8; 1024];
        let tn = tcp.read(&mut tbuf).unwrap();
        assert!(matches!(
            parse_auth_frame(&tbuf[..tn]).unwrap(),
            AuthControlMsg::AuthResult { status, mode, .. } if status == "ok" && mode == "free"
        ));

        // Toggle Encrypted then back to Free
        engine.set_security_mode(SecurityMode::Encrypted).unwrap();
        assert_eq!(engine.security_snapshot().mode, SecurityMode::Encrypted);
        engine.set_security_mode(SecurityMode::Free).unwrap();
        assert_eq!(engine.security_snapshot().mode, SecurityMode::Free);

        phone.send_to(&hello, udp_addr).unwrap();
        let (n, _) = phone.recv_from(&mut rbuf).unwrap();
        assert!(matches!(
            parse_auth_frame(&rbuf[..n]).unwrap(),
            AuthControlMsg::AuthResult { status, mode, .. } if status == "ok" && mode == "free"
        ));

        drop(tcp);
        drop(engine);
        let _ = std::fs::remove_file(trust_file);
    }

    #[test]
    fn tcp_concurrent_reconnect_not_blocked_by_idle_client() {
        let net_cfg = NetConfig {
            udp_bind: SocketAddr::from(([127, 0, 0, 1], 0)),
            tcp_bind: SocketAddr::from(([127, 0, 0, 1], 0)),
            discovery_port: None,
            idle_timeout: Duration::from_secs(2),
        };
        let (net, event_rx) = NetHandle::start(net_cfg).expect("bind");
        let tcp_addr = net.tcp_local_addr();
        let mock = MockBackend::new(TargetKind::XboxSeries);
        let mock_probe = mock.clone();
        let engine = CoreEngine::start_with_parts(net, event_rx, Box::new(mock), MappingProfile::default());

        // First client stays connected without sending FIN
        let _stale_tcp = TcpStream::connect(tcp_addr).expect("connect first");

        // Second client connects immediately and streams AuthHello + InputPacket
        let mut active_tcp = TcpStream::connect(tcp_addr).expect("connect second");
        active_tcp.set_nodelay(true).unwrap();
        active_tcp.set_read_timeout(Some(Duration::from_secs(1))).unwrap();

        let hello = encode_auth_frame(&AuthControlMsg::AuthHello {
            device_id: "tcp-2".into(),
            device_name: "USB Phone".into(),
            client_nonce_hex: hex_encode(&random_nonce_16()),
        })
        .unwrap();
        active_tcp.write_all(&hello).unwrap();
        let mut rbuf = [0u8; 512];
        let n = active_tcp.read(&mut rbuf).unwrap();
        assert!(matches!(
            parse_auth_frame(&rbuf[..n]).unwrap(),
            AuthControlMsg::AuthResult { status, mode, .. } if status == "ok" && mode == "free"
        ));

        let pkt = InputPacket {
            buttons: CanonicalButton::East.mask() as u16,
            sequence: 1,
            ..Default::default()
        };
        active_tcp.write_all(&pkt.to_bytes()).unwrap();
        thread::sleep(Duration::from_millis(80));
        assert!(mock_probe.last_state().unwrap().is_pressed(CanonicalButton::East));

        drop(active_tcp);
        drop(_stale_tcp);
        drop(engine);
    }

    #[test]
    fn redundant_set_security_mode_keeps_encrypted_session_and_revoke_disconnects_it() {
        let trust_file = std::env::temp_dir().join(format!(
            "glasspad_revoke_disc_test_{}.json",
            random_session_id()
        ));
        let net_cfg = NetConfig {
            udp_bind: SocketAddr::from(([127, 0, 0, 1], 0)),
            tcp_bind: SocketAddr::from(([127, 0, 0, 1], 0)),
            discovery_port: None,
            idle_timeout: Duration::from_secs(5),
        };
        let (net, event_rx) = NetHandle::start(net_cfg).expect("bind");
        let udp_addr = net.udp_local_addr();
        let mock = MockBackend::new(TargetKind::XboxSeries);
        let mock_probe = mock.clone();
        let engine = CoreEngine::start_with_factory_and_trust(
            net,
            event_rx,
            Box::new(mock),
            None,
            TargetPolicy::Fixed(TargetKind::XboxSeries),
            MappingProfile::default(),
            trust_file.clone(),
        );
        engine.set_security_mode(SecurityMode::Encrypted).unwrap();

        let phone = UdpSocket::bind("127.0.0.1:0").unwrap();
        phone.set_read_timeout(Some(Duration::from_secs(1))).unwrap();

        let code = engine.security_snapshot().pairing_code;
        let (x, pa) = spake2_client_start(&code);
        let client_nonce = random_nonce_16();
        let init = encode_auth_frame(&AuthControlMsg::PairInit {
            device_id: "dev-always".into(),
            device_name: "Pixel".into(),
            client_pub_hex: hex_encode(&pa),
            client_nonce_hex: hex_encode(&client_nonce),
        })
        .unwrap();
        phone.send_to(&init, udp_addr).unwrap();
        let mut rbuf = [0u8; 2048];
        let (n, _) = phone.recv_from(&mut rbuf).unwrap();
        let AuthControlMsg::PairChallenge {
            pair_id,
            server_pub_hex,
            server_nonce_hex,
        } = parse_auth_frame(&rbuf[..n]).unwrap()
        else {
            panic!("expected PairChallenge");
        };
        let cli = spake2_client_finish(
            &code,
            &x,
            &pa,
            &hex_decode(&server_pub_hex).unwrap(),
            "dev-always",
            "Pixel",
            &client_nonce,
            &hex_decode(&server_nonce_hex).unwrap(),
        )
        .unwrap();
        let verify = encode_auth_frame(&AuthControlMsg::PairVerify {
            pair_id: pair_id.clone(),
            proof_hex: hex_encode(&cli.client_proof),
        })
        .unwrap();
        phone.send_to(&verify, udp_addr).unwrap();
        let (n, _) = phone.recv_from(&mut rbuf).unwrap();
        assert!(matches!(
            parse_auth_frame(&rbuf[..n]).unwrap(),
            AuthControlMsg::PairResult { status, .. } if status == "pending_approval"
        ));

        engine
            .approve_pending_device(&pair_id, TrustDuration::Always)
            .unwrap();
        let (n, _) = phone.recv_from(&mut rbuf).unwrap();
        let AuthControlMsg::PairResult { session_id, .. } = parse_auth_frame(&rbuf[..n]).unwrap()
        else {
            panic!("expected PairResult");
        };
        let sid = session_id.unwrap();

        let ds1 = InputPacket {
            buttons: CanonicalButton::North.mask() as u16,
            sequence: 1,
            ..Default::default()
        };
        let enc1 = encrypt_with_key(&cli.session_key, sid, 1, DIR_PHONE_TO_PC, &ds1.to_bytes()).unwrap();
        phone.send_to(&enc1, udp_addr).unwrap();
        thread::sleep(Duration::from_millis(60));
        assert!(engine.snapshot().connected);
        assert!(mock_probe.last_state().unwrap().is_pressed(CanonicalButton::North));

        // Redundant set_security_mode(Encrypted) when already Encrypted must NOT kick active session!
        engine.set_security_mode(SecurityMode::Encrypted).unwrap();
        let ds2 = InputPacket {
            buttons: CanonicalButton::East.mask() as u16,
            sequence: 2,
            ..Default::default()
        };
        let enc2 = encrypt_with_key(&cli.session_key, sid, 2, DIR_PHONE_TO_PC, &ds2.to_bytes()).unwrap();
        phone.send_to(&enc2, udp_addr).unwrap();
        thread::sleep(Duration::from_millis(60));
        assert!(engine.snapshot().connected);
        assert!(mock_probe.last_state().unwrap().is_pressed(CanonicalButton::East));

        // Revoking active device immediately disconnects it, sends encrypted disconnect frame, and centers backend.
        assert!(engine.revoke_device("dev-always").unwrap());
        thread::sleep(Duration::from_millis(60));
        assert!(!engine.snapshot().connected);
        assert_eq!(mock_probe.last_state().unwrap(), CanonicalState::default());

        let (n, _) = phone.recv_from(&mut rbuf).unwrap();
        let hdr = parse_encrypted_header(&rbuf[..n]).unwrap();
        let pt = decrypt_with_key(
            &cli.session_key,
            sid,
            hdr.counter,
            DIR_PC_TO_PHONE,
            &rbuf[..ENC_HEADER_LEN],
            &rbuf[ENC_HEADER_LEN..ENC_HEADER_LEN + hdr.cipher_len],
        )
        .unwrap();
        assert!(matches!(
            parse_auth_frame(&pt).unwrap(),
            AuthControlMsg::AuthResult { status, .. } if status == "disconnected"
        ));

        drop(engine);
        let _ = std::fs::remove_file(trust_file);
    }

    #[test]
    fn disconnect_after_imu_in_same_batch_resets_backend_and_clears_connection() {
        let net_cfg = NetConfig {
            udp_bind: SocketAddr::from(([127, 0, 0, 1], 0)),
            tcp_bind: SocketAddr::from(([127, 0, 0, 1], 0)),
            discovery_port: None,
            idle_timeout: Duration::from_secs(5),
        };
        let (net, _unused_rx) = NetHandle::start(net_cfg).expect("bind");
        let (tx, rx) = mpsc::channel();
        let mock = MockBackend::new(TargetKind::XboxSeries);
        let mock_probe = mock.clone();
        let engine = CoreEngine::start_with_parts(net, rx, Box::new(mock), MappingProfile::default());

        let client = ClientAddr {
            addr: SocketAddr::from(([127, 0, 0, 1], 45000)),
            transport: TransportKind::Udp,
        };
        tx.send(NetEvent::Input {
            packet: InputPacket {
                buttons: CanonicalButton::South.mask() as u16,
                lx: 15000,
                sequence: 1,
                ..Default::default()
            },
            client,
        })
        .unwrap();
        thread::sleep(Duration::from_millis(40));
        assert!(engine.snapshot().connected);
        assert!(mock_probe.last_state().unwrap().is_pressed(CanonicalButton::South));

        // Enqueue IMU right before ClientDisconnected so both drain in the same worker batch.
        tx.send(NetEvent::Control {
            packet: ControlPacket::Imu {
                gyro_x: 100,
                gyro_y: -50,
                gyro_z: 25,
                accel_x: 0,
                accel_y: 0,
                accel_z: 1000,
                sequence: 2,
            },
            client,
        })
        .unwrap();
        tx.send(NetEvent::ClientDisconnected).unwrap();

        thread::sleep(Duration::from_millis(60));
        let snap = engine.snapshot();
        assert!(!snap.connected, "disconnect must override same-batch IMU update");
        assert!(snap.client.is_none());
        assert_eq!(snap.latest_state, CanonicalState::default());
        assert_eq!(mock_probe.last_state().unwrap(), CanonicalState::default());

        drop(engine);
    }
}
