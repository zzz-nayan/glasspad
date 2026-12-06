use std::collections::HashMap;
use std::fs;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use hmac::{Hmac, Mac};
use p256::ecdh::EphemeralSecret;
use p256::PublicKey;
use qrcode::render::{svg, unicode};
use qrcode::{EcLevel, QrCode};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;

type HmacSha256 = Hmac<Sha256>;

/// Wire magic bytes for AES-256-GCM encrypted hot-path frames (`"GE"`).
pub const ENC_MAGIC: [u8; 2] = [0x47, 0x45];
/// Fixed byte length of the `"GE"` encrypted frame header:
/// `magic(2) + session_id(4) + counter(8) + cipher_len(2)`.
pub const ENC_HEADER_LEN: usize = 16;
/// AES-256-GCM authentication tag size.
pub const AES_GCM_TAG_LEN: usize = 16;
/// Default pairing code validity window (10 minutes).
pub const DEFAULT_PAIR_CODE_TTL_SECS: u64 = 600;
/// Nonce direction tag for Phone -> PC encrypted frames.
pub const DIR_PHONE_TO_PC: [u8; 4] = *b"P2PC";
/// Nonce direction tag for PC -> Phone encrypted frames.
pub const DIR_PC_TO_PHONE: [u8; 4] = *b"PC2P";

#[derive(Debug, Error)]
pub enum SecurityError {
    #[error("invalid public key encoding")]
    InvalidPublicKey,
    #[error("invalid hex encoding")]
    InvalidHex,
    #[error("invalid encrypted frame header")]
    InvalidFrameHeader,
    #[error("unknown or expired session id {0}")]
    UnknownSession(u32),
    #[error("replayed or stale packet counter {0}")]
    ReplayDetected(u64),
    #[error("aead encryption/decryption failed")]
    CryptoFailed,
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("invalid duration '{0}'")]
    InvalidDuration(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SecurityMode {
    Free,
    Encrypted,
}

impl Default for SecurityMode {
    fn default() -> Self {
        Self::Free
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "seconds", rename_all = "snake_case")]
pub enum TrustDuration {
    Once,
    Always,
    CustomSeconds(u64),
}

impl TrustDuration {
    pub fn label(&self) -> String {
        match self {
            Self::Once => "This time only".to_string(),
            Self::Always => "Always".to_string(),
            Self::CustomSeconds(secs) => format_duration_human(*secs),
        }
    }
}

/// Parses duration strings like `once`, `always`, `20h`, `3d`, `45m`, `120s`, `3 days`, `20 hours`.
pub fn parse_duration_str(raw: &str) -> Result<TrustDuration, SecurityError> {
    let trimmed = raw.trim().to_ascii_lowercase();
    if trimmed.is_empty() {
        return Err(SecurityError::InvalidDuration(raw.to_string()));
    }
    match trimmed.as_str() {
        "once" | "session" | "one-time" => return Ok(TrustDuration::Once),
        "always" | "forever" | "perm" | "permanent" => return Ok(TrustDuration::Always),
        _ => {}
    }

    let compact: String = trimmed.chars().filter(|c| !c.is_whitespace()).collect();
    let split_idx = compact
        .find(|c: char| !c.is_ascii_digit())
        .ok_or_else(|| SecurityError::InvalidDuration(raw.to_string()))?;
    let (num_part, unit_part) = compact.split_at(split_idx);
    let value: u64 = num_part
        .parse()
        .map_err(|_| SecurityError::InvalidDuration(raw.to_string()))?;
    if value == 0 {
        return Err(SecurityError::InvalidDuration(raw.to_string()));
    }
    let multiplier = match unit_part {
        "s" | "sec" | "secs" | "second" | "seconds" => 1,
        "m" | "min" | "mins" | "minute" | "minutes" => 60,
        "h" | "hr" | "hrs" | "hour" | "hours" => 3600,
        "d" | "day" | "days" => 86_400,
        "w" | "wk" | "wks" | "week" | "weeks" => 604_800,
        _ => return Err(SecurityError::InvalidDuration(raw.to_string())),
    };
    value
        .checked_mul(multiplier)
        .map(TrustDuration::CustomSeconds)
        .ok_or_else(|| SecurityError::InvalidDuration(raw.to_string()))
}

pub fn format_duration_human(secs: u64) -> String {
    if secs % 86_400 == 0 && secs >= 86_400 {
        let d = secs / 86_400;
        if d == 1 {
            "1 day".to_string()
        } else {
            format!("{d} days")
        }
    } else if secs % 3600 == 0 && secs >= 3600 {
        let h = secs / 3600;
        if h == 1 {
            "1 hour".to_string()
        } else {
            format!("{h} hours")
        }
    } else if secs >= 60 {
        let m = secs / 60;
        if m == 1 {
            "1 min".to_string()
        } else {
            format!("{m} mins")
        }
    } else {
        format!("{secs} secs")
    }
}

pub fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrustedDevice {
    pub device_id: String,
    pub device_name: String,
    pub last_ip: Option<String>,
    pub key_hex: String,
    pub duration: TrustDuration,
    pub enabled: bool,
    pub paired_at_unix: u64,
    pub expires_at_unix: Option<u64>,
    pub last_seen_unix: u64,
}

impl TrustedDevice {
    pub fn is_expired_at(&self, now: u64) -> bool {
        match self.expires_at_unix {
            Some(exp) => now >= exp,
            None => false,
        }
    }

    pub fn is_allowed_at(&self, now: u64) -> bool {
        self.enabled && self.duration != TrustDuration::Once && !self.is_expired_at(now)
    }

    pub fn key_bytes(&self) -> Result<[u8; 32], SecurityError> {
        let bytes = hex_decode(&self.key_hex)?;
        if bytes.len() != 32 {
            return Err(SecurityError::InvalidHex);
        }
        let mut out = [0u8; 32];
        out.copy_from_slice(&bytes);
        Ok(out)
    }

    pub fn to_public_info(&self, now: u64, active: bool) -> TrustedDeviceInfo {
        let remaining_secs = self.expires_at_unix.map(|exp| exp.saturating_sub(now));
        TrustedDeviceInfo {
            device_id: self.device_id.clone(),
            device_name: self.device_name.clone(),
            last_ip: self.last_ip.clone(),
            duration: self.duration,
            duration_label: self.duration.label(),
            enabled: self.enabled,
            expired: self.is_expired_at(now),
            active,
            paired_at_unix: self.paired_at_unix,
            expires_at_unix: self.expires_at_unix,
            remaining_secs,
            last_seen_unix: self.last_seen_unix,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrustedDeviceInfo {
    pub device_id: String,
    pub device_name: String,
    pub last_ip: Option<String>,
    pub duration: TrustDuration,
    pub duration_label: String,
    pub enabled: bool,
    pub expired: bool,
    pub active: bool,
    pub paired_at_unix: u64,
    pub expires_at_unix: Option<u64>,
    pub remaining_secs: Option<u64>,
    pub last_seen_unix: u64,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct TrustStoreFile {
    #[serde(default)]
    mode: SecurityMode,
    #[serde(default)]
    devices: Vec<TrustedDevice>,
}

/// Persistent trust store storing `SecurityMode` and trusted client keys/durations.
#[derive(Debug)]
pub struct TrustStore {
    path: PathBuf,
    mode: SecurityMode,
    devices: Vec<TrustedDevice>,
}

impl TrustStore {
    pub fn default_path() -> PathBuf {
        if let Some(app_data) = std::env::var_os("APPDATA") {
            PathBuf::from(app_data)
                .join("Glasspad")
                .join("trusted_devices.json")
        } else if let Some(home) = std::env::var_os("HOME") {
            PathBuf::from(home)
                .join(".config")
                .join("glasspad")
                .join("trusted_devices.json")
        } else {
            PathBuf::from("trusted_devices.json")
        }
    }

    pub fn load_or_default(path: impl AsRef<Path>) -> Self {
        let path = path.as_ref().to_path_buf();
        if let Ok(raw) = fs::read_to_string(&path) {
            if let Ok(parsed) = serde_json::from_str::<TrustStoreFile>(&raw) {
                return Self {
                    path,
                    mode: parsed.mode,
                    devices: parsed.devices,
                };
            }
        }
        Self {
            path,
            mode: SecurityMode::Free,
            devices: Vec::new(),
        }
    }

    pub fn reload_from_disk(&mut self) {
        if let Ok(raw) = fs::read_to_string(&self.path) {
            if let Ok(parsed) = serde_json::from_str::<TrustStoreFile>(&raw) {
                self.mode = parsed.mode;
                self.devices = parsed.devices;
            }
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn mode(&self) -> SecurityMode {
        self.mode
    }

    pub fn set_mode(&mut self, mode: SecurityMode) -> Result<(), SecurityError> {
        self.mode = mode;
        self.save()
    }

    pub fn save(&self) -> Result<(), SecurityError> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }
        let payload = TrustStoreFile {
            mode: self.mode,
            devices: self.devices.clone(),
        };
        let serialized = serde_json::to_string_pretty(&payload)?;
        fs::write(&self.path, serialized)?;
        Ok(())
    }

    pub fn get(&self, device_id: &str) -> Option<&TrustedDevice> {
        self.devices.iter().find(|d| d.device_id == device_id)
    }

    pub fn get_allowed(&self, device_id: &str, now: u64) -> Option<&TrustedDevice> {
        self.devices
            .iter()
            .find(|d| d.device_id == device_id && d.is_allowed_at(now))
    }

    pub fn upsert_device(
        &mut self,
        device_id: String,
        device_name: String,
        last_ip: Option<String>,
        key: [u8; 32],
        duration: TrustDuration,
        now: u64,
    ) -> Result<TrustedDevice, SecurityError> {
        let expires_at_unix = match duration {
            TrustDuration::Once | TrustDuration::Always => None,
            TrustDuration::CustomSeconds(secs) => Some(now.saturating_add(secs)),
        };
        let entry = TrustedDevice {
            device_id: device_id.clone(),
            device_name,
            last_ip,
            key_hex: hex_encode(&key),
            duration,
            enabled: true,
            paired_at_unix: now,
            expires_at_unix,
            last_seen_unix: now,
        };
        if let Some(existing) = self.devices.iter_mut().find(|d| d.device_id == device_id) {
            *existing = entry.clone();
        } else {
            self.devices.push(entry.clone());
        }
        // Only persist permanent/timed devices to disk; Once stays in-memory only.
        if duration != TrustDuration::Once {
            self.save()?;
        }
        Ok(entry)
    }

    pub fn touch_last_seen(
        &mut self,
        device_id: &str,
        ip: Option<String>,
        now: u64,
    ) -> Result<(), SecurityError> {
        if let Some(dev) = self.devices.iter_mut().find(|d| d.device_id == device_id) {
            dev.last_seen_unix = now;
            if ip.is_some() {
                dev.last_ip = ip;
            }
            if dev.duration != TrustDuration::Once {
                self.save()?;
            }
        }
        Ok(())
    }

    pub fn set_enabled(&mut self, device_id: &str, enabled: bool) -> Result<bool, SecurityError> {
        let mut changed = false;
        if let Some(dev) = self.devices.iter_mut().find(|d| d.device_id == device_id) {
            dev.enabled = enabled;
            changed = true;
        }
        if changed {
            self.save()?;
        }
        Ok(changed)
    }

    pub fn set_duration(
        &mut self,
        device_id: &str,
        duration: TrustDuration,
        now: u64,
    ) -> Result<bool, SecurityError> {
        if duration == TrustDuration::Once {
            return self.revoke(device_id);
        }
        let mut changed = false;
        if let Some(dev) = self.devices.iter_mut().find(|d| d.device_id == device_id) {
            dev.duration = duration;
            dev.enabled = true;
            dev.expires_at_unix = match duration {
                TrustDuration::Always => None,
                TrustDuration::CustomSeconds(secs) => Some(now.saturating_add(secs)),
                TrustDuration::Once => None,
            };
            changed = true;
        }
        if changed {
            self.save()?;
        }
        Ok(changed)
    }

    pub fn revoke(&mut self, device_id: &str) -> Result<bool, SecurityError> {
        let before = self.devices.len();
        self.devices.retain(|d| d.device_id != device_id);
        let removed = self.devices.len() != before;
        if removed {
            self.save()?;
        }
        Ok(removed)
    }

    pub fn devices(&self) -> &[TrustedDevice] {
        &self.devices
    }

    pub fn list_public(
        &self,
        now: u64,
        active_device_ids: &[String],
    ) -> Vec<TrustedDeviceInfo> {
        self.devices
            .iter()
            .filter(|d| d.duration != TrustDuration::Once)
            .map(|d| {
                let active = active_device_ids.iter().any(|id| id == &d.device_id);
                d.to_public_info(now, active)
            })
            .collect()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingApprovalInfo {
    pub pair_id: String,
    pub device_id: String,
    pub device_name: String,
    pub remote_ip: String,
    pub transport: String,
    pub requested_at_unix: u64,
}

#[derive(Debug)]
pub struct PendingApproval {
    pub pair_id: String,
    pub device_id: String,
    pub device_name: String,
    pub remote_addr: SocketAddr,
    pub is_tcp: bool,
    pub session_key: [u8; 32],
    pub requested_at_unix: u64,
}

impl PendingApproval {
    pub fn to_info(&self) -> PendingApprovalInfo {
        PendingApprovalInfo {
            pair_id: self.pair_id.clone(),
            device_id: self.device_id.clone(),
            device_name: self.device_name.clone(),
            remote_ip: self.remote_addr.ip().to_string(),
            transport: if self.is_tcp {
                "TCP/ADB".to_string()
            } else {
                "UDP".to_string()
            },
            requested_at_unix: self.requested_at_unix,
        }
    }
}

struct EphemeralPairHandshaking {
    pair_id: String,
    device_id: String,
    device_name: String,
    remote_addr: SocketAddr,
    is_tcp: bool,
    shared_secret: [u8; 32],
    client_nonce: Vec<u8>,
    server_nonce: [u8; 16],
    created_at_unix: u64,
}

#[derive(Debug, Clone)]
pub enum PairPollResolution {
    PendingApproval,
    Approved {
        session_id: u32,
        duration: TrustDuration,
        expires_at_unix: Option<u64>,
    },
    Denied,
}

pub struct PairingManager {
    code: String,
    code_created_at_unix: u64,
    code_expires_at_unix: u64,
    handshaking: HashMap<String, EphemeralPairHandshaking>,
    pending_approvals: Vec<PendingApproval>,
    completed_outcomes: HashMap<String, (PairPollResolution, u64)>,
}

impl PairingManager {
    pub fn new() -> Self {
        let now = now_unix_secs();
        Self {
            code: generate_6_digit_code(),
            code_created_at_unix: now,
            code_expires_at_unix: now.saturating_add(DEFAULT_PAIR_CODE_TTL_SECS),
            handshaking: HashMap::new(),
            pending_approvals: Vec::new(),
            completed_outcomes: HashMap::new(),
        }
    }

    pub fn code(&self) -> &str {
        &self.code
    }

    pub fn ensure_fresh_code(&mut self, now: u64) -> &str {
        if now >= self.code_expires_at_unix {
            self.rotate_code(now);
        }
        &self.code
    }

    pub fn rotate_code(&mut self, now: u64) -> &str {
        self.code = generate_6_digit_code();
        self.code_created_at_unix = now;
        self.code_expires_at_unix = now.saturating_add(DEFAULT_PAIR_CODE_TTL_SECS);
        &self.code
    }

    pub fn code_expires_in_secs(&self, now: u64) -> u64 {
        self.code_expires_at_unix.saturating_sub(now)
    }

    pub fn pair_uri(&self, host: Option<&str>, port: u16) -> String {
        let h = host.unwrap_or("127.0.0.1");
        format!("glasspad://pair?host={h}&port={port}&code={}", self.code)
    }

    pub fn qr_svg(&self, host: Option<&str>, port: u16) -> String {
        let payload = self.pair_uri(host, port);
        match QrCode::with_error_correction_level(payload.as_bytes(), EcLevel::M) {
            Ok(code) => code
                .render::<svg::Color<'_>>()
                .min_dimensions(180, 180)
                .quiet_zone(true)
                .dark_color(svg::Color("#18191B"))
                .light_color(svg::Color("#EBE6DB"))
                .build(),
            Err(_) => String::new(),
        }
    }

    pub fn qr_terminal(&self, host: Option<&str>, port: u16) -> String {
        let payload = self.pair_uri(host, port);
        match QrCode::with_error_correction_level(payload.as_bytes(), EcLevel::M) {
            Ok(code) => code
                .render::<unicode::Dense1x2>()
                .dark_color(unicode::Dense1x2::Light)
                .light_color(unicode::Dense1x2::Dark)
                .quiet_zone(true)
                .build(),
            Err(_) => String::new(),
        }
    }

    /// Step 1 of pairing: client submits ephemeral P-256 SEC1 pubkey + nonce.
    /// Returns `(pair_id, server_pub_sec1_hex, server_nonce_hex)`.
    pub fn begin_pair(
        &mut self,
        device_id: String,
        device_name: String,
        client_pub_hex: &str,
        client_nonce_hex: &str,
        remote_addr: SocketAddr,
        is_tcp: bool,
        now: u64,
    ) -> Result<(String, String, String), SecurityError> {
        self.prune(now);

        let client_pub_bytes = hex_decode(client_pub_hex)?;
        let client_pub =
            PublicKey::from_sec1_bytes(&client_pub_bytes).map_err(|_| SecurityError::InvalidPublicKey)?;
        let client_nonce = hex_decode(client_nonce_hex)?;
        if client_nonce.len() < 8 || client_nonce.len() > 64 {
            return Err(SecurityError::InvalidHex);
        }

        let mut rng_seed = [0u8; 32];
        fill_random(&mut rng_seed);
        let server_secret = EphemeralSecret::random(&mut OsSeedRng);
        let server_pub_bytes = server_secret.public_key().to_sec1_bytes();
        let shared = server_secret.diffie_hellman(&client_pub);
        let shared_secret: [u8; 32] = (*shared.raw_secret_bytes()).into();

        let mut server_nonce = [0u8; 16];
        fill_random(&mut server_nonce);
        let mut pair_id_bytes = [0u8; 8];
        fill_random(&mut pair_id_bytes);
        let pair_id = hex_encode(&pair_id_bytes);

        self.handshaking.insert(
            pair_id.clone(),
            EphemeralPairHandshaking {
                pair_id: pair_id.clone(),
                device_id,
                device_name,
                remote_addr,
                is_tcp,
                shared_secret,
                client_nonce,
                server_nonce,
                created_at_unix: now,
            },
        );

        Ok((
            pair_id,
            hex_encode(server_pub_bytes.as_ref()),
            hex_encode(&server_nonce),
        ))
    }

    /// Step 2 of pairing: verifies the client's HMAC proof over the 6-digit pairing code.
    /// On success moves the session into `pending_approvals` for host user confirmation.
    pub fn verify_pair_code(
        &mut self,
        pair_id: &str,
        proof_hex: &str,
        now: u64,
    ) -> Result<bool, SecurityError> {
        self.ensure_fresh_code(now);
        let Some(hs) = self.handshaking.get(pair_id) else {
            return Ok(false);
        };
        let proof_bytes = hex_decode(proof_hex)?;
        let expected_ok = verify_pair_code_hmac(
            &self.code,
            &hs.shared_secret,
            &hs.client_nonce,
            &hs.server_nonce,
            &hs.device_id,
            &hs.device_name,
            &proof_bytes,
        );
        if !expected_ok {
            return Ok(false);
        }

        let hs = self.handshaking.remove(pair_id).expect("checked above");
        let session_key = derive_session_key(&hs.shared_secret, &hs.client_nonce, &hs.server_nonce);

        // Deduplicate same pair_id or same device_id in pending approvals.
        self.pending_approvals
            .retain(|p| p.pair_id != hs.pair_id && p.device_id != hs.device_id);
        self.pending_approvals.push(PendingApproval {
            pair_id: hs.pair_id,
            device_id: hs.device_id,
            device_name: hs.device_name,
            remote_addr: hs.remote_addr,
            is_tcp: hs.is_tcp,
            session_key,
            requested_at_unix: now,
        });
        Ok(true)
    }

    pub fn pending_approvals(&self) -> Vec<PendingApprovalInfo> {
        self.pending_approvals.iter().map(PendingApproval::to_info).collect()
    }

    pub fn take_pending(&mut self, pair_id: &str) -> Option<PendingApproval> {
        if let Some(idx) = self.pending_approvals.iter().position(|p| p.pair_id == pair_id) {
            Some(self.pending_approvals.remove(idx))
        } else {
            None
        }
    }

    pub fn record_outcome(
        &mut self,
        pair_id: String,
        resolution: PairPollResolution,
        now: u64,
    ) {
        self.completed_outcomes.insert(pair_id, (resolution, now));
    }

    pub fn poll_status(&mut self, pair_id: &str, now: u64) -> Option<PairPollResolution> {
        self.prune(now);
        if self.pending_approvals.iter().any(|p| p.pair_id == pair_id) {
            return Some(PairPollResolution::PendingApproval);
        }
        self.completed_outcomes
            .get(pair_id)
            .map(|(res, _)| res.clone())
    }

    pub fn prune(&mut self, now: u64) {
        self.handshaking
            .retain(|_, v| now.saturating_sub(v.created_at_unix) <= 180);
        self.pending_approvals
            .retain(|p| now.saturating_sub(p.requested_at_unix) <= 300);
        self.completed_outcomes
            .retain(|_, (_, ts)| now.saturating_sub(*ts) <= 120);
    }

    pub fn clear_pending(&mut self) {
        self.handshaking.clear();
        self.pending_approvals.clear();
        self.completed_outcomes.clear();
    }
}

impl Default for PairingManager {
    fn default() -> Self {
        Self::new()
    }
}

/// Active authenticated + encrypted session state for one connected client.
#[derive(Debug, Clone)]
pub struct SessionCipher {
    pub session_id: u32,
    pub device_id: String,
    pub device_name: String,
    pub key: [u8; 32],
    pub duration: TrustDuration,
    pub expires_at_unix: Option<u64>,
    tx_counter: u64,
    rx_initialized: bool,
    rx_max_counter: u64,
    rx_window: u64,
}

impl SessionCipher {
    pub fn new(
        session_id: u32,
        device_id: String,
        device_name: String,
        key: [u8; 32],
        duration: TrustDuration,
        expires_at_unix: Option<u64>,
    ) -> Self {
        Self {
            session_id,
            device_id,
            device_name,
            key,
            duration,
            expires_at_unix,
            tx_counter: 1,
            rx_initialized: false,
            rx_max_counter: 0,
            rx_window: 0,
        }
    }

    pub fn is_expired_at(&self, now: u64) -> bool {
        match self.expires_at_unix {
            Some(exp) => now >= exp,
            None => false,
        }
    }

    pub fn encrypt_frame(&mut self, dir: [u8; 4], plaintext: &[u8]) -> Result<Vec<u8>, SecurityError> {
        let counter = self.tx_counter;
        self.tx_counter = self.tx_counter.wrapping_add(1).max(1);
        encrypt_with_key(&self.key, self.session_id, counter, dir, plaintext)
    }

    pub fn decrypt_frame(
        &mut self,
        expected_dir: [u8; 4],
        frame: &[u8],
    ) -> Result<Vec<u8>, SecurityError> {
        let parsed = parse_encrypted_header(frame)?;
        if parsed.session_id != self.session_id {
            return Err(SecurityError::UnknownSession(parsed.session_id));
        }
        if !self.check_and_mark_rx(parsed.counter) {
            return Err(SecurityError::ReplayDetected(parsed.counter));
        }
        decrypt_with_key(
            &self.key,
            parsed.session_id,
            parsed.counter,
            expected_dir,
            &frame[..ENC_HEADER_LEN],
            &frame[ENC_HEADER_LEN..ENC_HEADER_LEN + parsed.cipher_len],
        )
    }

    fn check_and_mark_rx(&mut self, counter: u64) -> bool {
        if counter == 0 {
            return false;
        }
        if !self.rx_initialized {
            self.rx_initialized = true;
            self.rx_max_counter = counter;
            self.rx_window = 1;
            return true;
        }
        if counter > self.rx_max_counter {
            let shift = counter - self.rx_max_counter;
            if shift >= 64 {
                self.rx_window = 1;
            } else {
                self.rx_window = (self.rx_window << shift) | 1;
            }
            self.rx_max_counter = counter;
            true
        } else {
            let diff = self.rx_max_counter - counter;
            if diff >= 64 {
                return false;
            }
            let mask = 1u64 << diff;
            if (self.rx_window & mask) != 0 {
                return false;
            }
            self.rx_window |= mask;
            true
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EncryptedHeader {
    pub session_id: u32,
    pub counter: u64,
    pub cipher_len: usize,
}

pub fn parse_encrypted_header(buf: &[u8]) -> Result<EncryptedHeader, SecurityError> {
    if buf.len() < ENC_HEADER_LEN || buf[0..2] != ENC_MAGIC {
        return Err(SecurityError::InvalidFrameHeader);
    }
    let session_id = u32::from_le_bytes([buf[2], buf[3], buf[4], buf[5]]);
    let counter = u64::from_le_bytes([
        buf[6], buf[7], buf[8], buf[9], buf[10], buf[11], buf[12], buf[13],
    ]);
    let cipher_len = u16::from_le_bytes([buf[14], buf[15]]) as usize;
    if cipher_len < AES_GCM_TAG_LEN || buf.len() < ENC_HEADER_LEN + cipher_len {
        return Err(SecurityError::InvalidFrameHeader);
    }
    Ok(EncryptedHeader {
        session_id,
        counter,
        cipher_len,
    })
}

pub fn build_nonce(dir: [u8; 4], counter: u64) -> [u8; 12] {
    let mut nonce = [0u8; 12];
    nonce[0..4].copy_from_slice(&dir);
    nonce[4..12].copy_from_slice(&counter.to_le_bytes());
    nonce
}

pub fn encrypt_with_key(
    key: &[u8; 32],
    session_id: u32,
    counter: u64,
    dir: [u8; 4],
    plaintext: &[u8],
) -> Result<Vec<u8>, SecurityError> {
    let cipher = Aes256Gcm::new_from_slice(key).map_err(|_| SecurityError::CryptoFailed)?;
    let cipher_len = plaintext
        .len()
        .checked_add(AES_GCM_TAG_LEN)
        .filter(|l| *l <= u16::MAX as usize)
        .ok_or(SecurityError::CryptoFailed)?;

    let mut header = [0u8; ENC_HEADER_LEN];
    header[0..2].copy_from_slice(&ENC_MAGIC);
    header[2..6].copy_from_slice(&session_id.to_le_bytes());
    header[6..14].copy_from_slice(&counter.to_le_bytes());
    header[14..16].copy_from_slice(&(cipher_len as u16).to_le_bytes());

    let nonce_bytes = build_nonce(dir, counter);
    let nonce = Nonce::from(nonce_bytes);
    let ciphertext = cipher
        .encrypt(
            &nonce,
            Payload {
                msg: plaintext,
                aad: &header,
            },
        )
        .map_err(|_| SecurityError::CryptoFailed)?;

    let mut frame = Vec::with_capacity(ENC_HEADER_LEN + ciphertext.len());
    frame.extend_from_slice(&header);
    frame.extend_from_slice(&ciphertext);
    Ok(frame)
}

pub fn decrypt_with_key(
    key: &[u8; 32],
    _session_id: u32,
    counter: u64,
    dir: [u8; 4],
    aad_header: &[u8],
    ciphertext: &[u8],
) -> Result<Vec<u8>, SecurityError> {
    let cipher = Aes256Gcm::new_from_slice(key).map_err(|_| SecurityError::CryptoFailed)?;
    let nonce_bytes = build_nonce(dir, counter);
    let nonce = Nonce::from(nonce_bytes);
    cipher
        .decrypt(
            &nonce,
            Payload {
                msg: ciphertext,
                aad: aad_header,
            },
        )
        .map_err(|_| SecurityError::CryptoFailed)
}

pub fn derive_session_key(
    shared_secret: &[u8; 32],
    client_nonce: &[u8],
    server_nonce: &[u8],
) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(shared_secret);
    hasher.update(b"glasspad-session-v1");
    hasher.update(client_nonce);
    hasher.update(server_nonce);
    let digest = hasher.finalize();
    let mut key = [0u8; 32];
    key.copy_from_slice(&digest);
    key
}

pub fn compute_pair_code_hmac(
    code: &str,
    shared_secret: &[u8; 32],
    client_nonce: &[u8],
    server_nonce: &[u8],
    device_id: &str,
    device_name: &str,
) -> Vec<u8> {
    let mut mac = <HmacSha256 as Mac>::new_from_slice(code.as_bytes())
        .expect("HMAC accepts arbitrary key size");
    mac.update(shared_secret);
    mac.update(client_nonce);
    mac.update(server_nonce);
    mac.update(device_id.as_bytes());
    mac.update(device_name.as_bytes());
    mac.finalize().into_bytes().to_vec()
}

pub fn verify_pair_code_hmac(
    code: &str,
    shared_secret: &[u8; 32],
    client_nonce: &[u8],
    server_nonce: &[u8],
    device_id: &str,
    device_name: &str,
    candidate_proof: &[u8],
) -> bool {
    let mut mac = <HmacSha256 as Mac>::new_from_slice(code.as_bytes())
        .expect("HMAC accepts arbitrary key size");
    mac.update(shared_secret);
    mac.update(client_nonce);
    mac.update(server_nonce);
    mac.update(device_id.as_bytes());
    mac.update(device_name.as_bytes());
    mac.verify_slice(candidate_proof).is_ok()
}

pub fn compute_auth_hmac(
    session_key: &[u8; 32],
    label: &[u8],
    client_nonce: &[u8],
    server_nonce: &[u8],
) -> [u8; 32] {
    let mut mac = <HmacSha256 as Mac>::new_from_slice(session_key)
        .expect("HMAC accepts arbitrary key size");
    mac.update(label);
    mac.update(client_nonce);
    mac.update(server_nonce);
    let bytes = mac.finalize().into_bytes();
    let mut out = [0u8; 32];
    out.copy_from_slice(&bytes);
    out
}

pub fn verify_auth_hmac(
    session_key: &[u8; 32],
    label: &[u8],
    client_nonce: &[u8],
    server_nonce: &[u8],
    candidate: &[u8],
) -> bool {
    let mut mac = <HmacSha256 as Mac>::new_from_slice(session_key)
        .expect("HMAC accepts arbitrary key size");
    mac.update(label);
    mac.update(client_nonce);
    mac.update(server_nonce);
    mac.verify_slice(candidate).is_ok()
}

pub fn random_session_id() -> u32 {
    loop {
        let mut bytes = [0u8; 4];
        fill_random(&mut bytes);
        let sid = u32::from_le_bytes(bytes);
        if sid != 0 {
            return sid;
        }
    }
}

pub fn random_nonce_16() -> [u8; 16] {
    let mut out = [0u8; 16];
    fill_random(&mut out);
    out
}

pub fn generate_6_digit_code() -> String {
    let mut bytes = [0u8; 4];
    fill_random(&mut bytes);
    let val = u32::from_le_bytes(bytes) % 1_000_000;
    format!("{val:06}")
}

pub fn fill_random(dest: &mut [u8]) {
    getrandom::getrandom(dest).expect("OS RNG should always succeed");
}

pub fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

pub fn hex_decode(hex: &str) -> Result<Vec<u8>, SecurityError> {
    let trimmed = hex.trim();
    if trimmed.len() % 2 != 0 {
        return Err(SecurityError::InvalidHex);
    }
    let bytes = trimmed.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() / 2);
    for i in (0..bytes.len()).step_by(2) {
        let hi = from_hex_nibble(bytes[i])?;
        let lo = from_hex_nibble(bytes[i + 1])?;
        out.push((hi << 4) | lo);
    }
    Ok(out)
}

fn from_hex_nibble(b: u8) -> Result<u8, SecurityError> {
    match b {
        b'0'..=b'9' => Ok(b - b'0'),
        b'a'..=b'f' => Ok(b - b'a' + 10),
        b'A'..=b'F' => Ok(b - b'A' + 10),
        _ => Err(SecurityError::InvalidHex),
    }
}

/// Minimal `rand_core` 0.6 adapter for `p256::ecdh::EphemeralSecret::random`.
struct OsSeedRng;

impl p256::elliptic_curve::rand_core::RngCore for OsSeedRng {
    fn next_u32(&mut self) -> u32 {
        let mut b = [0u8; 4];
        fill_random(&mut b);
        u32::from_le_bytes(b)
    }

    fn next_u64(&mut self) -> u64 {
        let mut b = [0u8; 8];
        fill_random(&mut b);
        u64::from_le_bytes(b)
    }

    fn fill_bytes(&mut self, dest: &mut [u8]) {
        fill_random(dest);
    }

    fn try_fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), p256::elliptic_curve::rand_core::Error> {
        fill_random(dest);
        Ok(())
    }
}

impl p256::elliptic_curve::rand_core::CryptoRng for OsSeedRng {}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{IpAddr, Ipv4Addr};

    #[test]
    fn duration_parsing_works() {
        assert_eq!(parse_duration_str("once").unwrap(), TrustDuration::Once);
        assert_eq!(parse_duration_str("always").unwrap(), TrustDuration::Always);
        assert_eq!(
            parse_duration_str("20h").unwrap(),
            TrustDuration::CustomSeconds(20 * 3600)
        );
        assert_eq!(
            parse_duration_str("3 days").unwrap(),
            TrustDuration::CustomSeconds(3 * 86_400)
        );
        assert!(parse_duration_str("0h").is_err());
        assert!(parse_duration_str("xyz").is_err());
    }

    #[test]
    fn ecdh_pairing_and_aes_gcm_roundtrip_and_replay_guard() {
        let mut pm = PairingManager::new();
        let code = pm.code().to_string();
        assert_eq!(code.len(), 6);
        assert!(pm.qr_svg(Some("192.168.1.10"), 5555).contains("<svg"));
        assert!(!pm.qr_terminal(Some("192.168.1.10"), 5555).is_empty());

        let mut seed = [0u8; 32];
        fill_random(&mut seed);
        let client_secret = EphemeralSecret::random(&mut OsSeedRng);
        let client_pub_hex = hex_encode(client_secret.public_key().to_sec1_bytes().as_ref());
        let client_nonce = random_nonce_16();
        let addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 55)), 40000);

        let (pair_id, srv_pub_hex, srv_nonce_hex) = pm
            .begin_pair(
                "dev-1".to_string(),
                "Pixel 9".to_string(),
                &client_pub_hex,
                &hex_encode(&client_nonce),
                addr,
                false,
                1000,
            )
            .unwrap();

        let srv_pub = PublicKey::from_sec1_bytes(&hex_decode(&srv_pub_hex).unwrap()).unwrap();
        let srv_nonce = hex_decode(&srv_nonce_hex).unwrap();
        let shared_secret: [u8; 32] = (*client_secret.diffie_hellman(&srv_pub).raw_secret_bytes()).into();

        // Wrong code must fail verification without removing handshaking entry.
        let wrong_proof =
            compute_pair_code_hmac("000000", &shared_secret, &client_nonce, &srv_nonce, "dev-1", "Pixel 9");
        if code != "000000" {
            assert!(!pm
                .verify_pair_code(&pair_id, &hex_encode(&wrong_proof), 1001)
                .unwrap());
        }

        // Correct code passes and moves to pending approval.
        let good_proof =
            compute_pair_code_hmac(&code, &shared_secret, &client_nonce, &srv_nonce, "dev-1", "Pixel 9");
        assert!(pm
            .verify_pair_code(&pair_id, &hex_encode(&good_proof), 1002)
            .unwrap());
        assert_eq!(pm.pending_approvals().len(), 1);

        let pending = pm.take_pending(&pair_id).unwrap();
        let client_key = derive_session_key(&shared_secret, &client_nonce, &srv_nonce);
        assert_eq!(pending.session_key, client_key);

        // Encrypt with client key, decrypt with server SessionCipher, and verify replay rejection.
        let mut server_cipher = SessionCipher::new(
            42,
            pending.device_id,
            pending.device_name,
            pending.session_key,
            TrustDuration::Always,
            None,
        );
        let frame1 =
            encrypt_with_key(&client_key, 42, 1, DIR_PHONE_TO_PC, b"hello-ds4-packet").unwrap();
        let pt1 = server_cipher.decrypt_frame(DIR_PHONE_TO_PC, &frame1).unwrap();
        assert_eq!(pt1, b"hello-ds4-packet");

        // Replaying counter 1 must fail.
        assert!(matches!(
            server_cipher.decrypt_frame(DIR_PHONE_TO_PC, &frame1),
            Err(SecurityError::ReplayDetected(1))
        ));

        // Out-of-order within window works once: counter 5 then counter 3.
        let frame5 = encrypt_with_key(&client_key, 42, 5, DIR_PHONE_TO_PC, b"pkt-5").unwrap();
        let frame3 = encrypt_with_key(&client_key, 42, 3, DIR_PHONE_TO_PC, b"pkt-3").unwrap();
        assert_eq!(
            server_cipher.decrypt_frame(DIR_PHONE_TO_PC, &frame5).unwrap(),
            b"pkt-5"
        );
        assert_eq!(
            server_cipher.decrypt_frame(DIR_PHONE_TO_PC, &frame3).unwrap(),
            b"pkt-3"
        );
        assert!(matches!(
            server_cipher.decrypt_frame(DIR_PHONE_TO_PC, &frame3),
            Err(SecurityError::ReplayDetected(3))
        ));
    }

    #[test]
    fn trust_store_respects_custom_expiry_and_disable() {
        let dir = std::env::temp_dir().join(format!(
            "glasspad_trust_test_{}.json",
            random_session_id()
        ));
        let mut store = TrustStore::load_or_default(&dir);
        let key = [7u8; 32];

        store
            .upsert_device(
                "d1".into(),
                "Phone".into(),
                Some("192.168.1.5".into()),
                key,
                TrustDuration::CustomSeconds(3600),
                1000,
            )
            .unwrap();

        assert!(store.get_allowed("d1", 1000).is_some());
        assert!(store.get_allowed("d1", 4599).is_some());
        assert!(store.get_allowed("d1", 4600).is_none());

        store.set_duration("d1", TrustDuration::Always, 5000).unwrap();
        assert!(store.get_allowed("d1", 999_999).is_some());

        store.set_enabled("d1", false).unwrap();
        assert!(store.get_allowed("d1", 5001).is_none());

        let _ = fs::remove_file(&dir);
    }
}
