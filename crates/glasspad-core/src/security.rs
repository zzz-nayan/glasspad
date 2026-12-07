use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::net::{IpAddr, Ipv6Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use hmac::{Hmac, Mac};
use p256::elliptic_curve::bigint::U256;
use p256::elliptic_curve::ops::Reduce;
use p256::elliptic_curve::sec1::{FromEncodedPoint, ToEncodedPoint};
use p256::elliptic_curve::{Field, Group};
use p256::{AffinePoint, EncodedPoint, NonZeroScalar, ProjectivePoint, Scalar};
use qrcode::render::{svg, unicode};
use qrcode::{EcLevel, QrCode};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256, Sha512};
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

/// Maximum wrong pairing code attempts permitted for a single `pair_id`.
pub const MAX_PAIR_VERIFY_ATTEMPTS_PER_ID: u32 = 5;
/// Monotonic window after which per-IP and global pairing rate limits fully refresh (2 hours).
pub const PAIR_RATE_REFRESH_WINDOW: Duration = Duration::from_secs(7200);
/// Monotonic handshake validity window (`PairInit` -> `PairVerify`).
pub const HANDSHAKE_TTL: Duration = Duration::from_secs(180);
/// Monotonic pending user approval validity window.
pub const PENDING_APPROVAL_TTL: Duration = Duration::from_secs(300);
/// Monotonic completed poll outcome retention window.
pub const COMPLETED_OUTCOME_TTL: Duration = Duration::from_secs(120);
/// Bounded capacity for concurrent in-flight pairing handshakes.
pub const MAX_ACTIVE_HANDSHAKES: usize = 64;
/// Bounded concurrent in-flight handshakes allowed from a single IP.
pub const MAX_HANDSHAKES_PER_IP: usize = 4;
/// Bounded capacity for pending user approval prompts.
pub const MAX_PENDING_APPROVALS: usize = 16;
/// Bounded capacity for completed pairing outcomes awaiting poll.
pub const MAX_COMPLETED_OUTCOMES: usize = 64;
/// Bounded capacity for tracked rate-limit buckets.
pub const MAX_RATE_LIMIT_BUCKETS: usize = 256;
/// Sliding window for `PairInit` request rate limiting.
pub const PAIR_INIT_WINDOW: Duration = Duration::from_secs(60);
/// Maximum `PairInit` requests per IP within `PAIR_INIT_WINDOW`.
pub const MAX_PAIR_INITS_PER_IP_PER_MIN: u32 = 12;
/// Maximum global `PairInit` requests within `PAIR_INIT_WINDOW`.
pub const MAX_GLOBAL_PAIR_INITS_PER_MIN: u32 = 60;

pub const MAX_DEVICE_NAME_LEN: usize = 48;
pub const MAX_RAW_DEVICE_NAME_BYTES: usize = 256;
pub const MAX_DEVICE_ID_LEN: usize = 64;

/// RFC 9382 SPAKE2 P-256 generator blinding point M (compressed SEC1).
const SPAKE2_P256_M_HEX: &str =
    "02886e2f97ace46e55ba9dd7242579f2993b64e16ef3dcab95afd497333d8fa12f";
/// RFC 9382 SPAKE2 P-256 generator blinding point N (compressed SEC1).
const SPAKE2_P256_N_HEX: &str =
    "03d8bbd6c639c62937b04d997f38c3770719c629d7014d49a24b4f98baa1292b49";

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
    #[error("invalid device id")]
    InvalidDeviceId,
    #[error("invalid device name")]
    InvalidDeviceName,
    #[error("too many pairing attempts; try again in {0}s")]
    RateLimited(u64),
    #[error("too many active pairing requests; please retry shortly")]
    CapacityReached,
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

/// Validates a client `device_id`: non-empty, `<= 64` ASCII `[A-Za-z0-9._:-]`.
pub fn validate_device_id(raw: &str) -> Result<String, SecurityError> {
    if raw.is_empty() || raw.len() > MAX_DEVICE_ID_LEN {
        return Err(SecurityError::InvalidDeviceId);
    }
    if !raw
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':'))
    {
        return Err(SecurityError::InvalidDeviceId);
    }
    Ok(raw.to_string())
}

/// Sanitizes an untrusted device display name for UI, CLI, and logs:
/// strips ANSI CSI/OSC escape sequences, control characters, BiDi/zero-width
/// formatting codepoints, collapses whitespace, and caps length to 48 chars.
pub fn sanitize_device_name(raw: &str) -> String {
    let mut stripped_ansi = String::with_capacity(raw.len().min(MAX_RAW_DEVICE_NAME_BYTES));
    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            match chars.peek().copied() {
                Some('[') => {
                    chars.next();
                    // CSI sequence ends at final byte 0x40..=0x7E.
                    for next in chars.by_ref() {
                        if ('@'..='~').contains(&next) {
                            break;
                        }
                    }
                }
                Some(']') => {
                    chars.next();
                    // OSC sequence ends at BEL (\x07) or ST (\x1b\\).
                    while let Some(next) = chars.next() {
                        if next == '\x07' {
                            break;
                        }
                        if next == '\x1b' && chars.peek() == Some(&'\\') {
                            chars.next();
                            break;
                        }
                    }
                }
                Some(_) => {
                    chars.next();
                }
                None => {}
            }
            continue;
        }
        if c.is_control() || is_invisible_or_bidi_format(c) {
            continue;
        }
        stripped_ansi.push(c);
    }

    let mut clean = String::new();
    let mut prev_space = true;
    for c in stripped_ansi.chars() {
        if c.is_whitespace() {
            if !prev_space {
                clean.push(' ');
                prev_space = true;
            }
        } else {
            clean.push(c);
            prev_space = false;
        }
        if clean.chars().count() >= MAX_DEVICE_NAME_LEN {
            break;
        }
    }
    let trimmed = clean.trim().to_string();
    if trimmed.is_empty() {
        "Unknown Device".to_string()
    } else {
        trimmed
    }
}

fn is_invisible_or_bidi_format(c: char) -> bool {
    matches!(
        c,
        '\u{061C}'
            | '\u{200B}'..='\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2060}'..='\u{2069}'
            | '\u{FEFF}'
    )
}

/// Formats a host string for `glasspad://pair` URIs, bracketing IPv6 addresses.
pub fn format_uri_host(host: &str) -> String {
    let trimmed = host.trim();
    if trimmed.is_empty() {
        return "127.0.0.1".to_string();
    }
    if trimmed.starts_with('[') && trimmed.ends_with(']') {
        return trimmed.to_string();
    }
    if trimmed.parse::<Ipv6Addr>().is_ok() || trimmed.matches(':').count() >= 2 {
        format!("[{trimmed}]")
    } else {
        trimmed.to_string()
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
            device_name: sanitize_device_name(&self.device_name),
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

#[derive(Debug, Serialize, Deserialize)]
struct TrustStoreFile {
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
    load_error: Option<String>,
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

    /// Loads an existing trust store from disk or creates an empty `Free` store ONLY if the file
    /// does not exist yet. Any read or JSON parse error returns `Err` instead of degrading to `Free`.
    pub fn load(path: impl AsRef<Path>) -> Result<Self, SecurityError> {
        let path = path.as_ref().to_path_buf();
        let raw = match fs::read_to_string(&path) {
            Ok(s) => s,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                return Ok(Self {
                    path,
                    mode: SecurityMode::Free,
                    devices: Vec::new(),
                    load_error: None,
                });
            }
            Err(e) => return Err(SecurityError::Io(e)),
        };

        let parsed: TrustStoreFile = serde_json::from_str(&raw)?;
        let mut devices = Vec::with_capacity(parsed.devices.len());
        for mut dev in parsed.devices {
            if dev.duration == TrustDuration::Once {
                continue;
            }
            if validate_device_id(&dev.device_id).is_err() || dev.key_bytes().is_err() {
                continue;
            }
            dev.device_name = sanitize_device_name(&dev.device_name);
            dev.last_ip = dev.last_ip.and_then(|ip| {
                let clean = ip.trim();
                if clean.parse::<IpAddr>().is_ok() {
                    Some(clean.to_string())
                } else {
                    None
                }
            });
            devices.push(dev);
        }
        Ok(Self {
            path,
            mode: parsed.mode,
            devices,
            load_error: None,
        })
    }

    /// Loads the trust store, failing **closed** into `SecurityMode::Encrypted` (with zero
    /// trusted devices) if an existing trust file is unreadable or fails to parse.
    pub fn load_or_default(path: impl AsRef<Path>) -> Self {
        let path = path.as_ref().to_path_buf();
        match Self::load(&path) {
            Ok(store) => store,
            Err(err) => Self {
                path,
                mode: SecurityMode::Encrypted,
                devices: Vec::new(),
                load_error: Some(err.to_string()),
            },
        }
    }

    pub fn load_error(&self) -> Option<&str> {
        self.load_error.as_deref()
    }

    pub fn reload_from_disk(&mut self) -> Result<(), SecurityError> {
        match Self::load(&self.path) {
            Ok(loaded) => {
                self.mode = loaded.mode;
                self.devices = loaded.devices;
                self.load_error = None;
                Ok(())
            }
            Err(err) => {
                self.mode = SecurityMode::Encrypted;
                self.devices.clear();
                self.load_error = Some(err.to_string());
                Err(err)
            }
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn mode(&self) -> SecurityMode {
        self.mode
    }

    fn backup_corrupt_if_needed(&self) {
        if self.load_error.is_some() && self.path.exists() {
            let backup_name = format!(
                "{}.corrupt.{}.bak",
                self.path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("trusted_devices.json"),
                now_unix_secs()
            );
            let backup_path = self.path.with_file_name(backup_name);
            let _ = fs::copy(&self.path, &backup_path);
        }
    }

    pub fn set_mode(&mut self, mode: SecurityMode) -> Result<(), SecurityError> {
        self.backup_corrupt_if_needed();
        self.mode = mode;
        self.save()?;
        self.load_error = None;
        Ok(())
    }

    pub fn save(&self) -> Result<(), SecurityError> {
        if let Some(parent) = self.path.parent() {
            ensure_private_dir(parent)?;
        }
        // Never persist Once devices to disk — they live in memory only.
        let persisted_devices: Vec<TrustedDevice> = self
            .devices
            .iter()
            .filter(|d| d.duration != TrustDuration::Once)
            .cloned()
            .collect();
        let payload = TrustStoreFile {
            mode: self.mode,
            devices: persisted_devices,
        };
        let serialized = serde_json::to_string_pretty(&payload)?;
        atomic_write_private_file(&self.path, serialized.as_bytes())?;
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
        let device_id = validate_device_id(&device_id)?;
        let device_name = sanitize_device_name(&device_name);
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
        let had_persisted = self
            .devices
            .iter()
            .any(|d| d.device_id == device_id && d.duration != TrustDuration::Once);
        if let Some(existing) = self.devices.iter_mut().find(|d| d.device_id == device_id) {
            *existing = entry.clone();
        } else {
            self.devices.push(entry.clone());
        }
        if duration != TrustDuration::Once || had_persisted {
            self.backup_corrupt_if_needed();
            self.save()?;
            self.load_error = None;
        }
        Ok(entry)
    }

    pub fn remove_once_devices(&mut self) {
        self.devices.retain(|d| d.duration != TrustDuration::Once);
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
        let mut was_once = false;
        if let Some(dev) = self.devices.iter_mut().find(|d| d.device_id == device_id) {
            dev.enabled = enabled;
            was_once = dev.duration == TrustDuration::Once;
            changed = true;
        }
        if changed && !was_once {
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
        let was_persisted = self
            .devices
            .iter()
            .any(|d| d.device_id == device_id && d.duration != TrustDuration::Once);
        let before = self.devices.len();
        self.devices.retain(|d| d.device_id != device_id);
        let removed = self.devices.len() != before;
        if removed && was_persisted {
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

fn ensure_private_dir(dir: &Path) -> io::Result<()> {
    if dir.as_os_str().is_empty() {
        return Ok(());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
        if !dir.exists() {
            std::fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(dir)?;
        } else {
            let _ = fs::set_permissions(dir, fs::Permissions::from_mode(0o700));
        }
    }
    #[cfg(not(unix))]
    {
        fs::create_dir_all(dir)?;
    }
    Ok(())
}

fn atomic_write_private_file(path: &Path, data: &[u8]) -> io::Result<()> {
    let base_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("trusted_devices.json");
    let pid = std::process::id();

    let mut attempts = 0;
    let (tmp_path, mut file) = loop {
        let mut nonce = [0u8; 4];
        fill_random(&mut nonce);
        let suffix = u32::from_le_bytes(nonce);
        let candidate = path.with_file_name(format!("{base_name}.tmp.{pid}.{suffix:08x}"));
        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        match opts.open(&candidate) {
            Ok(f) => break (candidate, f),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists && attempts < 8 => {
                attempts += 1;
                continue;
            }
            Err(e) => return Err(e),
        }
    };

    let write_res = (|| -> io::Result<()> {
        file.write_all(data)?;
        file.flush()?;
        file.sync_all()?;
        Ok(())
    })();

    drop(file);

    if let Err(e) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(e);
    }

    if let Err(e) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(e);
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
    }

    Ok(())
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
    pub server_proof_hex: String,
    pub requested_at_unix: u64,
    kc_a: [u8; 32],
    tt_hash: [u8; 64],
    requested_at: Instant,
}

impl PendingApproval {
    pub fn to_info(&self) -> PendingApprovalInfo {
        PendingApprovalInfo {
            pair_id: self.pair_id.clone(),
            device_id: self.device_id.clone(),
            device_name: sanitize_device_name(&self.device_name),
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
    session_key: [u8; 32],
    kc_a: [u8; 32],
    tt_hash: [u8; 64],
    server_proof_hex: String,
    code_epoch: u64,
    failed_attempts: u32,
    created_at: Instant,
}

#[derive(Debug, Clone)]
pub enum PairPollResolution {
    PendingApproval {
        server_proof_hex: String,
    },
    Approved {
        session_id: u32,
        duration: TrustDuration,
        expires_at_unix: Option<u64>,
        server_proof_hex: String,
    },
    Denied,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PairVerifyOutcome {
    Verified {
        server_proof_hex: String,
    },
    BadCode {
        pair_invalidated: bool,
        code_rotated: bool,
        attempts_remaining: u32,
        cooldown_secs: Option<u64>,
    },
    RateLimited {
        retry_after_secs: u64,
    },
    ExpiredOrUnknown,
}

#[derive(Debug, Clone)]
struct PairRateBucket {
    window_started_at: Instant,
    last_activity_at: Instant,
    failed_guesses: u32,
    cooldown_until: Option<Instant>,
    init_window_start: Instant,
    init_count: u32,
}

impl PairRateBucket {
    fn new(now: Instant) -> Self {
        Self {
            window_started_at: now,
            last_activity_at: now,
            failed_guesses: 0,
            cooldown_until: None,
            init_window_start: now,
            init_count: 0,
        }
    }

    fn refresh_if_due(&mut self, now: Instant) {
        if now.saturating_duration_since(self.window_started_at) >= PAIR_RATE_REFRESH_WINDOW {
            self.window_started_at = now;
            self.failed_guesses = 0;
            self.cooldown_until = None;
        }
        if let Some(until) = self.cooldown_until {
            if now >= until {
                self.cooldown_until = None;
            }
        }
        if now.saturating_duration_since(self.init_window_start) >= PAIR_INIT_WINDOW {
            self.init_window_start = now;
            self.init_count = 0;
        }
    }

    fn cooldown_remaining_secs(&mut self, now: Instant) -> Option<u64> {
        self.refresh_if_due(now);
        self.cooldown_until.map(|until| {
            let rem = until.saturating_duration_since(now);
            rem.as_secs().max(1)
        })
    }
}

struct CompletedOutcome {
    resolution: PairPollResolution,
    recorded_at: Instant,
}

pub struct PairingManager {
    code: String,
    code_epoch: u64,
    code_created_at: Instant,
    code_expires_at: Instant,
    handshaking: HashMap<String, EphemeralPairHandshaking>,
    pending_approvals: Vec<PendingApproval>,
    completed_outcomes: HashMap<String, CompletedOutcome>,
    ip_rate_limits: HashMap<IpAddr, PairRateBucket>,
    global_rate_limit: PairRateBucket,
}

impl PairingManager {
    pub fn new() -> Self {
        Self::new_at(Instant::now())
    }

    pub fn new_at(now: Instant) -> Self {
        Self {
            code: generate_6_digit_code(),
            code_epoch: 1,
            code_created_at: now,
            code_expires_at: now + Duration::from_secs(DEFAULT_PAIR_CODE_TTL_SECS),
            handshaking: HashMap::new(),
            pending_approvals: Vec::new(),
            completed_outcomes: HashMap::new(),
            ip_rate_limits: HashMap::new(),
            global_rate_limit: PairRateBucket::new(now),
        }
    }

    pub fn code(&self) -> &str {
        &self.code
    }

    pub fn ensure_fresh_code(&mut self) -> &str {
        self.ensure_fresh_code_at(Instant::now())
    }

    pub fn ensure_fresh_code_at(&mut self, now: Instant) -> &str {
        if now >= self.code_expires_at {
            self.rotate_code_at(now);
        }
        &self.code
    }

    pub fn rotate_code(&mut self) -> &str {
        self.rotate_code_at(Instant::now())
    }

    pub fn rotate_code_at(&mut self, now: Instant) -> &str {
        self.code = generate_6_digit_code();
        self.code_epoch = self.code_epoch.wrapping_add(1).max(1);
        self.code_created_at = now;
        self.code_expires_at = now + Duration::from_secs(DEFAULT_PAIR_CODE_TTL_SECS);
        // Existing handshakes bound to the previous code are invalidated immediately.
        self.handshaking.clear();
        &self.code
    }

    pub fn code_expires_in_secs(&self) -> u64 {
        self.code_expires_in_secs_at(Instant::now())
    }

    pub fn code_expires_in_secs_at(&self, now: Instant) -> u64 {
        self.code_expires_at.saturating_duration_since(now).as_secs()
    }

    pub fn pair_uri(&self, host: Option<&str>, port: u16) -> String {
        let h = format_uri_host(host.unwrap_or("127.0.0.1"));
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

    /// Step 1 of SPAKE2 pairing: client submits `pA = x*G + w*M` (SEC1 pubkey) + client nonce.
    /// Returns `(pair_id, server_pub_pB_sec1_hex, server_nonce_hex)`.
    pub fn begin_pair(
        &mut self,
        device_id: String,
        device_name: String,
        client_pub_hex: &str,
        client_nonce_hex: &str,
        remote_addr: SocketAddr,
        is_tcp: bool,
    ) -> Result<(String, String, String), SecurityError> {
        self.begin_pair_at(
            device_id,
            device_name,
            client_pub_hex,
            client_nonce_hex,
            remote_addr,
            is_tcp,
            Instant::now(),
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn begin_pair_at(
        &mut self,
        device_id: String,
        device_name: String,
        client_pub_hex: &str,
        client_nonce_hex: &str,
        remote_addr: SocketAddr,
        is_tcp: bool,
        now: Instant,
    ) -> Result<(String, String, String), SecurityError> {
        self.prune_at(now);
        self.ensure_fresh_code_at(now);

        let device_id = validate_device_id(&device_id)?;
        if device_name.len() > MAX_RAW_DEVICE_NAME_BYTES || device_name.contains('\0') {
            return Err(SecurityError::InvalidDeviceName);
        }
        let safe_device_name = sanitize_device_name(&device_name);

        let ip = remote_addr.ip();
        if let Some(secs) = self.global_rate_limit.cooldown_remaining_secs(now) {
            return Err(SecurityError::RateLimited(secs));
        }
        if let Some(secs) = self.ip_cooldown_remaining_secs(ip, now) {
            return Err(SecurityError::RateLimited(secs));
        }

        self.global_rate_limit.refresh_if_due(now);
        self.global_rate_limit.last_activity_at = now;
        if self.global_rate_limit.init_count >= MAX_GLOBAL_PAIR_INITS_PER_MIN {
            let rem = PAIR_INIT_WINDOW
                .saturating_sub(now.saturating_duration_since(self.global_rate_limit.init_window_start))
                .as_secs()
                .max(1);
            return Err(SecurityError::RateLimited(rem));
        }
        {
            let bucket = self.ensure_ip_bucket(ip, now);
            bucket.refresh_if_due(now);
            bucket.last_activity_at = now;
            if bucket.init_count >= MAX_PAIR_INITS_PER_IP_PER_MIN {
                let rem = PAIR_INIT_WINDOW
                    .saturating_sub(now.saturating_duration_since(bucket.init_window_start))
                    .as_secs()
                    .max(1);
                return Err(SecurityError::RateLimited(rem));
            }
            bucket.init_count += 1;
        }
        self.global_rate_limit.init_count += 1;

        // Enforce per-IP and global bounded handshake map size before running EC ops.
        let ip_count = self
            .handshaking
            .values()
            .filter(|h| h.remote_addr.ip() == ip)
            .count();
        if ip_count >= MAX_HANDSHAKES_PER_IP {
            if let Some(oldest_key) = self
                .handshaking
                .iter()
                .filter(|(_, h)| h.remote_addr.ip() == ip)
                .min_by_key(|(_, h)| h.created_at)
                .map(|(k, _)| k.clone())
            {
                self.handshaking.remove(&oldest_key);
            }
        }
        if self.handshaking.len() >= MAX_ACTIVE_HANDSHAKES {
            return Err(SecurityError::CapacityReached);
        }

        let client_pub_bytes = hex_decode(client_pub_hex)?;
        let client_nonce = hex_decode(client_nonce_hex)?;
        if client_nonce.len() < 8 || client_nonce.len() > 64 {
            return Err(SecurityError::InvalidHex);
        }

        let server_nonce = random_nonce_16();
        let spake = spake2_server_finish(
            &self.code,
            &client_pub_bytes,
            &device_id,
            &device_name,
            &client_nonce,
            &server_nonce,
        )?;

        let mut pair_id_bytes = [0u8; 8];
        fill_random(&mut pair_id_bytes);
        let pair_id = hex_encode(&pair_id_bytes);

        self.handshaking.insert(
            pair_id.clone(),
            EphemeralPairHandshaking {
                pair_id: pair_id.clone(),
                device_id,
                device_name: safe_device_name,
                remote_addr,
                is_tcp,
                session_key: spake.session_key,
                kc_a: spake.kc_a,
                tt_hash: spake.tt_hash,
                server_proof_hex: hex_encode(&spake.server_proof),
                code_epoch: self.code_epoch,
                failed_attempts: 0,
                created_at: now,
            },
        );

        Ok((
            pair_id,
            hex_encode(&spake.server_pub_bytes),
            hex_encode(&server_nonce),
        ))
    }

    /// Step 2 of SPAKE2 pairing: verifies client confirmation MAC `cA`.
    /// Enforces per-`pair_id` limit (5 failures -> invalidate & rotate code) and
    /// monotonic rate limits that automatically refresh after 2 hours.
    pub fn verify_pair_code(
        &mut self,
        pair_id: &str,
        proof_hex: &str,
        remote_ip: IpAddr,
    ) -> Result<PairVerifyOutcome, SecurityError> {
        self.verify_pair_code_at(pair_id, proof_hex, remote_ip, Instant::now())
    }

    pub fn verify_pair_code_at(
        &mut self,
        pair_id: &str,
        proof_hex: &str,
        remote_ip: IpAddr,
        now: Instant,
    ) -> Result<PairVerifyOutcome, SecurityError> {
        self.prune_at(now);
        self.ensure_fresh_code_at(now);

        if let Some(secs) = self.global_rate_limit.cooldown_remaining_secs(now) {
            return Ok(PairVerifyOutcome::RateLimited {
                retry_after_secs: secs,
            });
        }
        if let Some(secs) = self.ip_cooldown_remaining_secs(remote_ip, now) {
            return Ok(PairVerifyOutcome::RateLimited {
                retry_after_secs: secs,
            });
        }

        let Some(hs) = self.handshaking.get(pair_id) else {
            // Idempotent UDP retry recovery: if the client already passed verification and is
            // awaiting approval, re-verify its proof without charging a false failure.
            if let Some(pending) = self
                .pending_approvals
                .iter()
                .find(|p| p.pair_id == pair_id && p.remote_addr.ip() == remote_ip)
            {
                let retry_ok = match hex_decode(proof_hex) {
                    Ok(proof_bytes) if proof_bytes.len() == 32 => {
                        let mut mac = <HmacSha256 as Mac>::new_from_slice(&pending.kc_a)
                            .expect("HMAC accepts arbitrary key size");
                        mac.update(&pending.tt_hash);
                        mac.verify_slice(&proof_bytes).is_ok()
                    }
                    _ => false,
                };
                if retry_ok {
                    return Ok(PairVerifyOutcome::Verified {
                        server_proof_hex: pending.server_proof_hex.clone(),
                    });
                }
            }
            self.record_verify_failure(remote_ip, now, false);
            return Ok(PairVerifyOutcome::ExpiredOrUnknown);
        };
        if hs.remote_addr.ip() != remote_ip {
            self.record_verify_failure(remote_ip, now, false);
            return Ok(PairVerifyOutcome::ExpiredOrUnknown);
        }
        if hs.code_epoch != self.code_epoch {
            self.handshaking.remove(pair_id);
            return Ok(PairVerifyOutcome::ExpiredOrUnknown);
        }

        let proof_ok = match hex_decode(proof_hex) {
            Ok(proof_bytes) if proof_bytes.len() == 32 => {
                let mut mac = <HmacSha256 as Mac>::new_from_slice(&hs.kc_a)
                    .expect("HMAC accepts arbitrary key size");
                mac.update(&hs.tt_hash);
                mac.verify_slice(&proof_bytes).is_ok()
            }
            _ => false,
        };

        if !proof_ok {
            let pair_failed = {
                let hs_mut = self.handshaking.get_mut(pair_id).expect("checked above");
                hs_mut.failed_attempts = hs_mut.failed_attempts.saturating_add(1);
                hs_mut.failed_attempts
            };
            let pair_invalidated = pair_failed >= MAX_PAIR_VERIFY_ATTEMPTS_PER_ID;
            if pair_invalidated {
                self.handshaking.remove(pair_id);
            }
            let (code_rotated, cooldown_secs, ip_failures) =
                self.record_verify_failure(remote_ip, now, pair_invalidated);
            let pair_invalidated = pair_invalidated || code_rotated;
            let attempts_remaining = if pair_invalidated {
                0
            } else {
                let ip_remaining = MAX_PAIR_VERIFY_ATTEMPTS_PER_ID
                    .saturating_sub(ip_failures % MAX_PAIR_VERIFY_ATTEMPTS_PER_ID);
                MAX_PAIR_VERIFY_ATTEMPTS_PER_ID
                    .saturating_sub(pair_failed)
                    .min(ip_remaining)
            };

            return Ok(PairVerifyOutcome::BadCode {
                pair_invalidated,
                code_rotated,
                attempts_remaining,
                cooldown_secs,
            });
        }

        let hs = self.handshaking.remove(pair_id).expect("checked above");
        if let Some(bucket) = self.ip_rate_limits.get_mut(&remote_ip) {
            bucket.failed_guesses = 0;
            bucket.cooldown_until = None;
        }

        // Deduplicate same pair_id or same device_id in pending approvals, and bound capacity.
        self.pending_approvals
            .retain(|p| p.pair_id != hs.pair_id && p.device_id != hs.device_id);
        while self.pending_approvals.len() >= MAX_PENDING_APPROVALS {
            self.pending_approvals.remove(0);
        }
        let server_proof_hex = hs.server_proof_hex.clone();
        self.pending_approvals.push(PendingApproval {
            pair_id: hs.pair_id,
            device_id: hs.device_id,
            device_name: hs.device_name,
            remote_addr: hs.remote_addr,
            is_tcp: hs.is_tcp,
            session_key: hs.session_key,
            server_proof_hex: server_proof_hex.clone(),
            requested_at_unix: now_unix_secs(),
            kc_a: hs.kc_a,
            tt_hash: hs.tt_hash,
            requested_at: now,
        });
        Ok(PairVerifyOutcome::Verified { server_proof_hex })
    }

    fn ensure_ip_bucket(&mut self, ip: IpAddr, now: Instant) -> &mut PairRateBucket {
        if !self.ip_rate_limits.contains_key(&ip)
            && self.ip_rate_limits.len() >= MAX_RATE_LIMIT_BUCKETS
        {
            // Never let unauthenticated PairInit floods evict an IP currently in an active cooldown
            // while non-cooldown buckets exist; otherwise evict the bucket whose cooldown expires soonest.
            let evict_ip = self
                .ip_rate_limits
                .iter()
                .filter(|(_, b)| b.cooldown_until.map(|u| now >= u).unwrap_or(true))
                .min_by_key(|(_, b)| (b.failed_guesses, b.last_activity_at))
                .map(|(k, _)| *k)
                .or_else(|| {
                    self.ip_rate_limits
                        .iter()
                        .min_by_key(|(_, b)| b.cooldown_until.unwrap_or(now))
                        .map(|(k, _)| *k)
                });
            if let Some(target_ip) = evict_ip {
                self.ip_rate_limits.remove(&target_ip);
            }
        }
        self.ip_rate_limits
            .entry(ip)
            .or_insert_with(|| PairRateBucket::new(now))
    }

    fn ip_cooldown_remaining_secs(&mut self, ip: IpAddr, now: Instant) -> Option<u64> {
        self.ip_rate_limits
            .get_mut(&ip)
            .and_then(|b| b.cooldown_remaining_secs(now))
    }

    fn record_verify_failure(
        &mut self,
        ip: IpAddr,
        now: Instant,
        force_rotate: bool,
    ) -> (bool, Option<u64>, u32) {
        let (ip_failures, ip_cooldown) = {
            let bucket = self.ensure_ip_bucket(ip, now);
            bucket.refresh_if_due(now);
            bucket.last_activity_at = now;
            bucket.failed_guesses = bucket.failed_guesses.saturating_add(1);
            let cooldown_dur = cooldown_for_failures(bucket.failed_guesses);
            if let Some(dur) = cooldown_dur {
                // Never extend a cooldown beyond the remaining 2-hour refresh window.
                let until_refresh = (bucket.window_started_at + PAIR_RATE_REFRESH_WINDOW)
                    .saturating_duration_since(now);
                let effective = dur.min(until_refresh);
                if !effective.is_zero() {
                    bucket.cooldown_until = Some(now + effective);
                }
            }
            (
                bucket.failed_guesses,
                bucket.cooldown_until.map(|u| u.saturating_duration_since(now).as_secs().max(1)),
            )
        };

        self.global_rate_limit.refresh_if_due(now);
        self.global_rate_limit.last_activity_at = now;
        self.global_rate_limit.failed_guesses =
            self.global_rate_limit.failed_guesses.saturating_add(1);
        let global_failures = self.global_rate_limit.failed_guesses;
        if global_failures >= 25 && global_failures % 10 == 0 {
            let until_refresh = (self.global_rate_limit.window_started_at
                + PAIR_RATE_REFRESH_WINDOW)
                .saturating_duration_since(now);
            let effective = Duration::from_secs(60).min(until_refresh);
            if !effective.is_zero() {
                self.global_rate_limit.cooldown_until = Some(now + effective);
            }
        }

        let should_rotate = force_rotate
            || (ip_failures > 0 && ip_failures % MAX_PAIR_VERIFY_ATTEMPTS_PER_ID == 0)
            || (global_failures > 0 && global_failures % 10 == 0);
        if should_rotate {
            self.rotate_code_at(now);
        }

        (should_rotate, ip_cooldown, ip_failures)
    }

    pub fn pending_approvals(&self) -> Vec<PendingApprovalInfo> {
        self.pending_approvals
            .iter()
            .map(PendingApproval::to_info)
            .collect()
    }

    pub fn take_pending(&mut self, pair_id: &str) -> Option<PendingApproval> {
        if let Some(idx) = self
            .pending_approvals
            .iter()
            .position(|p| p.pair_id == pair_id)
        {
            Some(self.pending_approvals.remove(idx))
        } else {
            None
        }
    }

    pub fn record_outcome(&mut self, pair_id: String, resolution: PairPollResolution) {
        self.record_outcome_at(pair_id, resolution, Instant::now());
    }

    pub fn record_outcome_at(
        &mut self,
        pair_id: String,
        resolution: PairPollResolution,
        now: Instant,
    ) {
        if self.completed_outcomes.len() >= MAX_COMPLETED_OUTCOMES
            && !self.completed_outcomes.contains_key(&pair_id)
        {
            if let Some(oldest_key) = self
                .completed_outcomes
                .iter()
                .min_by_key(|(_, o)| o.recorded_at)
                .map(|(k, _)| k.clone())
            {
                self.completed_outcomes.remove(&oldest_key);
            }
        }
        self.completed_outcomes.insert(
            pair_id,
            CompletedOutcome {
                resolution,
                recorded_at: now,
            },
        );
    }

    pub fn poll_status(&mut self, pair_id: &str) -> Option<PairPollResolution> {
        self.poll_status_at(pair_id, Instant::now())
    }

    pub fn poll_status_at(&mut self, pair_id: &str, now: Instant) -> Option<PairPollResolution> {
        self.prune_at(now);
        if let Some(pending) = self
            .pending_approvals
            .iter()
            .find(|p| p.pair_id == pair_id)
        {
            return Some(PairPollResolution::PendingApproval {
                server_proof_hex: pending.server_proof_hex.clone(),
            });
        }
        self.completed_outcomes
            .get(pair_id)
            .map(|o| o.resolution.clone())
    }

    pub fn prune(&mut self) {
        self.prune_at(Instant::now());
    }

    pub fn prune_at(&mut self, now: Instant) {
        self.handshaking
            .retain(|_, v| now.saturating_duration_since(v.created_at) <= HANDSHAKE_TTL);
        self.pending_approvals
            .retain(|p| now.saturating_duration_since(p.requested_at) <= PENDING_APPROVAL_TTL);
        self.completed_outcomes
            .retain(|_, o| now.saturating_duration_since(o.recorded_at) <= COMPLETED_OUTCOME_TTL);
        self.ip_rate_limits.retain(|_, b| {
            b.refresh_if_due(now);
            let within_refresh =
                now.saturating_duration_since(b.window_started_at) < PAIR_RATE_REFRESH_WINDOW;
            let has_active_state =
                b.failed_guesses > 0 || b.cooldown_until.is_some() || b.init_count > 0;
            within_refresh && has_active_state
        });
        self.global_rate_limit.refresh_if_due(now);
    }

    pub fn clear_pending(&mut self) {
        self.handshaking.clear();
        self.pending_approvals.clear();
        self.completed_outcomes.clear();
    }
}

fn cooldown_for_failures(failed_guesses: u32) -> Option<Duration> {
    if failed_guesses < 5 || failed_guesses % 5 != 0 {
        return None;
    }
    if failed_guesses >= 15 {
        Some(Duration::from_secs(900)) // 15 minutes
    } else if failed_guesses >= 10 {
        Some(Duration::from_secs(300)) // 5 minutes
    } else {
        Some(Duration::from_secs(30)) // 30 seconds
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
            device_name: sanitize_device_name(&device_name),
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
        // Read-only replay check first; NEVER mutate replay window until AES-GCM tag succeeds!
        if !self.is_rx_counter_acceptable(parsed.counter) {
            return Err(SecurityError::ReplayDetected(parsed.counter));
        }
        let plaintext = decrypt_with_key(
            &self.key,
            parsed.session_id,
            parsed.counter,
            expected_dir,
            &frame[..ENC_HEADER_LEN],
            &frame[ENC_HEADER_LEN..ENC_HEADER_LEN + parsed.cipher_len],
        )?;
        self.mark_rx_counter(parsed.counter);
        Ok(plaintext)
    }

    fn is_rx_counter_acceptable(&self, counter: u64) -> bool {
        if counter == 0 {
            return false;
        }
        if !self.rx_initialized {
            return true;
        }
        if counter > self.rx_max_counter {
            return true;
        }
        let diff = self.rx_max_counter - counter;
        if diff >= 64 {
            return false;
        }
        let mask = 1u64 << diff;
        (self.rx_window & mask) == 0
    }

    fn mark_rx_counter(&mut self, counter: u64) {
        if counter == 0 {
            return;
        }
        if !self.rx_initialized {
            self.rx_initialized = true;
            self.rx_max_counter = counter;
            self.rx_window = 1;
            return;
        }
        if counter > self.rx_max_counter {
            let shift = counter - self.rx_max_counter;
            if shift >= 64 {
                self.rx_window = 1;
            } else {
                self.rx_window = (self.rx_window << shift) | 1;
            }
            self.rx_max_counter = counter;
        } else {
            let diff = self.rx_max_counter - counter;
            if diff < 64 {
                self.rx_window |= 1u64 << diff;
            }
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

// ==================== SPAKE2 over P-256 (RFC 9382) ====================

#[derive(Debug)]
pub struct Spake2ServerOutput {
    pub server_pub_bytes: Vec<u8>,
    pub session_key: [u8; 32],
    pub kc_a: [u8; 32],
    pub tt_hash: [u8; 64],
    pub server_proof: [u8; 32],
}

#[derive(Debug)]
pub struct Spake2ClientOutput {
    pub session_key: [u8; 32],
    pub client_proof: [u8; 32],
    pub expected_server_proof: [u8; 32],
}

fn spake2_point_from_sec1_hex(hex_str: &str) -> ProjectivePoint {
    let bytes = hex_decode(hex_str).expect("hardcoded SEC1 hex must be valid");
    parse_p256_point(&bytes).expect("hardcoded RFC 9382 point must be valid")
}

fn parse_p256_point(bytes: &[u8]) -> Result<ProjectivePoint, SecurityError> {
    let ep = EncodedPoint::from_bytes(bytes).map_err(|_| SecurityError::InvalidPublicKey)?;
    let affine_opt: Option<AffinePoint> = AffinePoint::from_encoded_point(&ep).into();
    let affine = affine_opt.ok_or(SecurityError::InvalidPublicKey)?;
    let proj = ProjectivePoint::from(affine);
    if bool::from(proj.is_identity()) {
        return Err(SecurityError::InvalidPublicKey);
    }
    Ok(proj)
}

fn encode_p256_uncompressed(pt: &ProjectivePoint) -> Result<Vec<u8>, SecurityError> {
    if bool::from(pt.is_identity()) {
        return Err(SecurityError::InvalidPublicKey);
    }
    let affine = pt.to_affine();
    Ok(affine.to_encoded_point(false).as_bytes().to_vec())
}

pub fn spake2_password_scalar(code: &str) -> Scalar {
    let mut hasher = Sha512::new();
    hasher.update(b"glasspad-spake2-pw-v1");
    hasher.update(code.as_bytes());
    let digest = hasher.finalize();

    // Exact big-endian 64-byte modular reduction modulo P-256 curve order `n`:
    // val = hi * 2^256 + lo (mod n)
    let s64 = Scalar::from(u64::MAX) + Scalar::ONE;
    let s128 = s64 * s64;
    let s256 = s128 * s128;

    let hi_arr: [u8; 32] = digest[0..32].try_into().expect("32 bytes");
    let lo_arr: [u8; 32] = digest[32..64].try_into().expect("32 bytes");
    let hi = <Scalar as Reduce<U256>>::reduce_bytes(&hi_arr.into());
    let lo = <Scalar as Reduce<U256>>::reduce_bytes(&lo_arr.into());
    let mut w = hi * s256 + lo;
    if bool::from(w.is_zero()) {
        w = Scalar::ONE;
    }
    w
}

fn spake2_derive_transcript_keys(
    device_id: &str,
    device_name: &str,
    client_nonce: &[u8],
    server_nonce: &[u8],
    pa_bytes: &[u8],
    pb_bytes: &[u8],
    z_bytes: &[u8],
    w_bytes: &[u8],
) -> ([u8; 32], [u8; 32], [u8; 64], [u8; 32], [u8; 32]) {
    let mut tt = Vec::with_capacity(512);
    append_len_prefixed(&mut tt, b"glasspad-spake2-v1");
    append_len_prefixed(&mut tt, device_id.as_bytes());
    append_len_prefixed(&mut tt, device_name.as_bytes());
    append_len_prefixed(&mut tt, client_nonce);
    append_len_prefixed(&mut tt, server_nonce);
    append_len_prefixed(&mut tt, pa_bytes);
    append_len_prefixed(&mut tt, pb_bytes);
    append_len_prefixed(&mut tt, z_bytes);
    append_len_prefixed(&mut tt, w_bytes);

    let tt_digest = Sha512::digest(&tt);
    let mut tt_hash = [0u8; 64];
    tt_hash.copy_from_slice(&tt_digest);

    let ke = &tt_hash[0..32];
    let ka = &tt_hash[32..64];

    let mut sk_hasher = Sha256::new();
    sk_hasher.update(b"glasspad-session-v2");
    sk_hasher.update(ke);
    sk_hasher.update(client_nonce);
    sk_hasher.update(server_nonce);
    let mut session_key = [0u8; 32];
    session_key.copy_from_slice(&sk_hasher.finalize());

    let mut kca_hasher = Sha256::new();
    kca_hasher.update(b"glasspad-spake2-confirm-a");
    kca_hasher.update(ka);
    let mut kc_a = [0u8; 32];
    kc_a.copy_from_slice(&kca_hasher.finalize());

    let mut kcb_hasher = Sha256::new();
    kcb_hasher.update(b"glasspad-spake2-confirm-b");
    kcb_hasher.update(ka);
    let mut kc_b = [0u8; 32];
    kc_b.copy_from_slice(&kcb_hasher.finalize());

    let mut mac_a =
        <HmacSha256 as Mac>::new_from_slice(&kc_a).expect("HMAC accepts arbitrary key size");
    mac_a.update(&tt_hash);
    let mut c_a = [0u8; 32];
    c_a.copy_from_slice(&mac_a.finalize().into_bytes());

    let mut mac_b =
        <HmacSha256 as Mac>::new_from_slice(&kc_b).expect("HMAC accepts arbitrary key size");
    mac_b.update(&tt_hash);
    let mut c_b = [0u8; 32];
    c_b.copy_from_slice(&mac_b.finalize().into_bytes());

    (session_key, kc_a, tt_hash, c_a, c_b)
}

fn append_len_prefixed(dst: &mut Vec<u8>, slice: &[u8]) {
    dst.extend_from_slice(&(slice.len() as u64).to_le_bytes());
    dst.extend_from_slice(slice);
}

pub fn spake2_client_start(code: &str) -> (Scalar, Vec<u8>) {
    let nz = NonZeroScalar::random(&mut OsSeedRng);
    let x = *nz.as_ref();
    let pa = spake2_client_pub_with_scalar(code, &x);
    (x, pa)
}

pub fn spake2_client_pub_with_scalar(code: &str, x: &Scalar) -> Vec<u8> {
    let m = spake2_point_from_sec1_hex(SPAKE2_P256_M_HEX);
    let w = spake2_password_scalar(code);
    let pa = ProjectivePoint::GENERATOR * *x + m * w;
    encode_p256_uncompressed(&pa).expect("ephemeral SPAKE2 point cannot be identity")
}

pub fn spake2_client_finish(
    code: &str,
    x: &Scalar,
    client_pub_bytes: &[u8],
    server_pub_bytes: &[u8],
    device_id: &str,
    device_name: &str,
    client_nonce: &[u8],
    server_nonce: &[u8],
) -> Result<Spake2ClientOutput, SecurityError> {
    let pa_pt = parse_p256_point(client_pub_bytes)?;
    let pa_canonical = encode_p256_uncompressed(&pa_pt)?;
    let pb_pt = parse_p256_point(server_pub_bytes)?;
    let pb_canonical = encode_p256_uncompressed(&pb_pt)?;

    let n = spake2_point_from_sec1_hex(SPAKE2_P256_N_HEX);
    let w = spake2_password_scalar(code);
    let q_server = pb_pt - n * w;
    if bool::from(q_server.is_identity()) {
        return Err(SecurityError::InvalidPublicKey);
    }
    let z_pt = q_server * *x;
    let z_bytes = encode_p256_uncompressed(&z_pt)?;
    let w_bytes: [u8; 32] = w.to_bytes().into();

    let (session_key, _kc_a, _tt_hash, c_a, c_b) = spake2_derive_transcript_keys(
        device_id,
        device_name,
        client_nonce,
        server_nonce,
        &pa_canonical,
        &pb_canonical,
        &z_bytes,
        &w_bytes,
    );

    Ok(Spake2ClientOutput {
        session_key,
        client_proof: c_a,
        expected_server_proof: c_b,
    })
}

pub fn spake2_server_finish(
    code: &str,
    client_pub_bytes: &[u8],
    device_id: &str,
    device_name: &str,
    client_nonce: &[u8],
    server_nonce: &[u8],
) -> Result<Spake2ServerOutput, SecurityError> {
    let nz = NonZeroScalar::random(&mut OsSeedRng);
    let y = *nz.as_ref();
    spake2_server_finish_with_scalar(
        code,
        &y,
        client_pub_bytes,
        device_id,
        device_name,
        client_nonce,
        server_nonce,
    )
}

pub fn spake2_server_finish_with_scalar(
    code: &str,
    y: &Scalar,
    client_pub_bytes: &[u8],
    device_id: &str,
    device_name: &str,
    client_nonce: &[u8],
    server_nonce: &[u8],
) -> Result<Spake2ServerOutput, SecurityError> {
    let pa_pt = parse_p256_point(client_pub_bytes)?;
    let pa_canonical = encode_p256_uncompressed(&pa_pt)?;

    let m = spake2_point_from_sec1_hex(SPAKE2_P256_M_HEX);
    let n = spake2_point_from_sec1_hex(SPAKE2_P256_N_HEX);
    let w = spake2_password_scalar(code);

    let q_client = pa_pt - m * w;
    if bool::from(q_client.is_identity()) {
        return Err(SecurityError::InvalidPublicKey);
    }

    let pb_pt = ProjectivePoint::GENERATOR * *y + n * w;
    let pb_bytes = encode_p256_uncompressed(&pb_pt)?;
    let z_pt = q_client * *y;
    let z_bytes = encode_p256_uncompressed(&z_pt)?;
    let w_bytes: [u8; 32] = w.to_bytes().into();

    let (session_key, kc_a, tt_hash, _c_a, server_proof) = spake2_derive_transcript_keys(
        device_id,
        device_name,
        client_nonce,
        server_nonce,
        &pa_canonical,
        &pb_bytes,
        &z_bytes,
        &w_bytes,
    );

    Ok(Spake2ServerOutput {
        server_pub_bytes: pb_bytes,
        session_key,
        kc_a,
        tt_hash,
        server_proof,
    })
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

/// Minimal `rand_core` 0.6 adapter for `p256` RNG.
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

    fn try_fill_bytes(
        &mut self,
        dest: &mut [u8],
    ) -> Result<(), p256::elliptic_curve::rand_core::Error> {
        fill_random(dest);
        Ok(())
    }
}

impl p256::elliptic_curve::rand_core::CryptoRng for OsSeedRng {}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Ipv4Addr;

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
    fn ipv6_pair_uri_brackets_host_and_sanitizes_device_name() {
        let pm = PairingManager::new();
        let v6 = pm.pair_uri(Some("fe80::1"), 5555);
        assert!(v6.starts_with("glasspad://pair?host=[fe80::1]&port=5555&code="), "got {v6}");
        let v6_already = pm.pair_uri(Some("[::1]"), 5555);
        assert!(v6_already.starts_with("glasspad://pair?host=[::1]&port=5555&code="));
        let v4 = pm.pair_uri(Some("192.168.1.10"), 5555);
        assert!(v4.starts_with("glasspad://pair?host=192.168.1.10&port=5555&code="));

        assert_eq!(
            sanitize_device_name("Evil\x1b[31m\n\r\u{202E}Phone\x07\x1b]0;title\x07"),
            "EvilPhone"
        );
        assert_eq!(sanitize_device_name("   \n\x1b[2J  "), "Unknown Device");
        assert_eq!(sanitize_device_name(&"A".repeat(80)).len(), MAX_DEVICE_NAME_LEN);
        assert!(validate_device_id("gp-123_abc:1.0").is_ok());
        assert!(validate_device_id("bad\nid").is_err());
        assert!(validate_device_id("").is_err());
    }

    #[test]
    fn spake2_deterministic_cross_platform_test_vector() {
        // Cross-checked against Android Kotlin P-256 SPAKE2 implementation.
        let x = Scalar::from(7u64);
        let y = Scalar::from(11u64);
        let code = "123456";
        let device_id = "gp-test-1";
        let device_name = "Pixel 9";
        let client_nonce = [1u8; 16];
        let server_nonce = [2u8; 16];

        let pa = spake2_client_pub_with_scalar(code, &x);
        let srv = spake2_server_finish_with_scalar(
            code,
            &y,
            &pa,
            device_id,
            device_name,
            &client_nonce,
            &server_nonce,
        )
        .unwrap();
        let cli = spake2_client_finish(
            code,
            &x,
            &pa,
            &srv.server_pub_bytes,
            device_id,
            device_name,
            &client_nonce,
            &server_nonce,
        )
        .unwrap();

        assert_eq!(cli.session_key, srv.session_key);
        assert_eq!(cli.expected_server_proof, srv.server_proof);

        // Emit deterministic constants for cross-verification in Android unit test.
        eprintln!("VECTOR pa={}", hex_encode(&pa));
        eprintln!("VECTOR pb={}", hex_encode(&srv.server_pub_bytes));
        eprintln!("VECTOR sk={}", hex_encode(&cli.session_key));
        eprintln!("VECTOR ca={}", hex_encode(&cli.client_proof));
        eprintln!("VECTOR cb={}", hex_encode(&cli.expected_server_proof));
    }

    #[test]
    fn forged_huge_counter_does_not_corrupt_replay_window() {
        let key = [42u8; 32];
        let mut server_cipher = SessionCipher::new(
            77,
            "dev-1".into(),
            "Pixel 9".into(),
            key,
            TrustDuration::Always,
            None,
        );

        let frame1 = encrypt_with_key(&key, 77, 1, DIR_PHONE_TO_PC, b"pkt-1").unwrap();
        assert_eq!(server_cipher.decrypt_frame(DIR_PHONE_TO_PC, &frame1).unwrap(), b"pkt-1");

        // Attacker injects forged frame with counter 1_000_000 and bad tag
        let mut forged = encrypt_with_key(&[99u8; 32], 77, 1_000_000, DIR_PHONE_TO_PC, b"forged").unwrap();
        assert!(matches!(
            server_cipher.decrypt_frame(DIR_PHONE_TO_PC, &forged),
            Err(SecurityError::CryptoFailed)
        ));

        // Attacker also tries forged frame at exact next counter 2
        let forged2 = encrypt_with_key(&[99u8; 32], 77, 2, DIR_PHONE_TO_PC, b"forged-2").unwrap();
        assert!(matches!(
            server_cipher.decrypt_frame(DIR_PHONE_TO_PC, &forged2),
            Err(SecurityError::CryptoFailed)
        ));

        // Mutate tag on genuine frame
        let mut tampered = encrypt_with_key(&key, 77, 2, DIR_PHONE_TO_PC, b"pkt-2").unwrap();
        let last = tampered.len() - 1;
        tampered[last] ^= 0xFF;
        assert!(matches!(
            server_cipher.decrypt_frame(DIR_PHONE_TO_PC, &tampered),
            Err(SecurityError::CryptoFailed)
        ));
        let _ = &mut forged;

        // Legitimate frame with counter 2 MUST still succeed!
        let frame2 = encrypt_with_key(&key, 77, 2, DIR_PHONE_TO_PC, b"pkt-2").unwrap();
        assert_eq!(server_cipher.decrypt_frame(DIR_PHONE_TO_PC, &frame2).unwrap(), b"pkt-2");
        assert!(matches!(
            server_cipher.decrypt_frame(DIR_PHONE_TO_PC, &frame2),
            Err(SecurityError::ReplayDetected(2))
        ));
    }

    #[test]
    fn spake2_pairing_and_aes_gcm_roundtrip_and_replay_guard() {
        let t0 = Instant::now();
        let mut pm = PairingManager::new_at(t0);
        let code = pm.code().to_string();
        assert_eq!(code.len(), 6);
        assert!(pm.qr_svg(Some("192.168.1.10"), 5555).contains("<svg"));
        assert!(!pm.qr_terminal(Some("192.168.1.10"), 5555).is_empty());

        let (x, client_pub_bytes) = spake2_client_start(&code);
        let client_pub_hex = hex_encode(&client_pub_bytes);
        let client_nonce = random_nonce_16();
        let addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 55)), 40000);

        let (pair_id, srv_pub_hex, srv_nonce_hex) = pm
            .begin_pair_at(
                "dev-1".to_string(),
                "Pixel\x1b[31m\n 9".to_string(),
                &client_pub_hex,
                &hex_encode(&client_nonce),
                addr,
                false,
                t0,
            )
            .unwrap();

        let srv_pub = hex_decode(&srv_pub_hex).unwrap();
        let srv_nonce = hex_decode(&srv_nonce_hex).unwrap();

        // Wrong proof must fail verification without removing handshaking entry (up to 4 times).
        let wrong_proof = [0xAAu8; 32];
        let res_bad = pm
            .verify_pair_code_at(
                &pair_id,
                &hex_encode(&wrong_proof),
                addr.ip(),
                t0 + Duration::from_secs(1),
            )
            .unwrap();
        assert!(matches!(
            res_bad,
            PairVerifyOutcome::BadCode {
                pair_invalidated: false,
                code_rotated: false,
                attempts_remaining: 4,
                cooldown_secs: None,
            }
        ));

        // Correct SPAKE2 confirmation passes, authenticates server, and sanitizes prompt name.
        let cli_out = spake2_client_finish(
            &code,
            &x,
            &client_pub_bytes,
            &srv_pub,
            "dev-1",
            "Pixel\x1b[31m\n 9",
            &client_nonce,
            &srv_nonce,
        )
        .unwrap();

        let res_ok = pm
            .verify_pair_code_at(
                &pair_id,
                &hex_encode(&cli_out.client_proof),
                addr.ip(),
                t0 + Duration::from_secs(2),
            )
            .unwrap();
        assert_eq!(
            res_ok,
            PairVerifyOutcome::Verified {
                server_proof_hex: hex_encode(&cli_out.expected_server_proof)
            }
        );

        let approvals = pm.pending_approvals();
        assert_eq!(approvals.len(), 1);
        assert_eq!(approvals[0].device_name, "Pixel 9");

        let pending = pm.take_pending(&pair_id).unwrap();
        assert_eq!(pending.session_key, cli_out.session_key);

        let mut server_cipher = SessionCipher::new(
            42,
            pending.device_id,
            pending.device_name,
            pending.session_key,
            TrustDuration::Always,
            None,
        );
        let frame1 = encrypt_with_key(
            &cli_out.session_key,
            42,
            1,
            DIR_PHONE_TO_PC,
            b"hello-ds4-packet",
        )
        .unwrap();
        assert_eq!(
            server_cipher.decrypt_frame(DIR_PHONE_TO_PC, &frame1).unwrap(),
            b"hello-ds4-packet"
        );
        assert!(matches!(
            server_cipher.decrypt_frame(DIR_PHONE_TO_PC, &frame1),
            Err(SecurityError::ReplayDetected(1))
        ));

        let frame5 =
            encrypt_with_key(&cli_out.session_key, 42, 5, DIR_PHONE_TO_PC, b"pkt-5").unwrap();
        let frame3 =
            encrypt_with_key(&cli_out.session_key, 42, 3, DIR_PHONE_TO_PC, b"pkt-3").unwrap();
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
    fn pairing_limits_rotate_code_cooldown_never_permanent_and_refresh_after_2_hours() {
        let t0 = Instant::now();
        let mut pm = PairingManager::new_at(t0);
        let initial_code = pm.code().to_string();
        let addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 88)), 41000);

        let (_x, pa) = spake2_client_start(&initial_code);
        let (pair_id, _, _) = pm
            .begin_pair_at(
                "dev-atk".into(),
                "Attacker".into(),
                &hex_encode(&pa),
                &hex_encode(&[1u8; 16]),
                addr,
                false,
                t0,
            )
            .unwrap();

        let bad_proof = hex_encode(&[0x11u8; 32]);
        for i in 1..=4 {
            let out = pm
                .verify_pair_code_at(&pair_id, &bad_proof, addr.ip(), t0 + Duration::from_secs(i))
                .unwrap();
            assert!(matches!(
                out,
                PairVerifyOutcome::BadCode {
                    pair_invalidated: false,
                    code_rotated: false,
                    ..
                }
            ));
        }

        // 5th failure invalidates pair_id, rotates code, and applies 30s cooldown.
        let out5 = pm
            .verify_pair_code_at(&pair_id, &bad_proof, addr.ip(), t0 + Duration::from_secs(5))
            .unwrap();
        assert!(matches!(
            out5,
            PairVerifyOutcome::BadCode {
                pair_invalidated: true,
                code_rotated: true,
                attempts_remaining: 0,
                cooldown_secs: Some(30),
            }
        ));
        assert_ne!(pm.code(), initial_code);

        // During cooldown, new PairInit and PairVerify are rejected immediately.
        let err = pm
            .begin_pair_at(
                "dev-atk".into(),
                "Attacker".into(),
                &hex_encode(&pa),
                &hex_encode(&[2u8; 16]),
                addr,
                false,
                t0 + Duration::from_secs(10),
            )
            .unwrap_err();
        assert!(matches!(err, SecurityError::RateLimited(_)));

        // After 31 seconds (NOT permanently blocked!), phone can pair again cleanly!
        let t_after_30s = t0 + Duration::from_secs(36);
        let current_code = pm.code().to_string();
        let (x2, pa2) = spake2_client_start(&current_code);
        let cnonce2 = [3u8; 16];
        let (pair_id2, pb2_hex, snonce2_hex) = pm
            .begin_pair_at(
                "dev-atk".into(),
                "Attacker".into(),
                &hex_encode(&pa2),
                &hex_encode(&cnonce2),
                addr,
                false,
                t_after_30s,
            )
            .unwrap();

        // Fail 10 more times across two pair_ids to trigger escalating 5m -> 15m cooldowns.
        for j in 1..=5 {
            let res = pm
                .verify_pair_code_at(
                    &pair_id2,
                    &bad_proof,
                    addr.ip(),
                    t_after_30s + Duration::from_secs(j),
                )
                .unwrap();
            if j == 5 {
                assert!(matches!(
                    res,
                    PairVerifyOutcome::BadCode {
                        pair_invalidated: true,
                        code_rotated: true,
                        cooldown_secs: Some(300),
                        ..
                    }
                ));
            }
        }

        // Wait 5m cooldown, fail 5 more times -> 15m cooldown.
        let t_after_5m = t_after_30s + Duration::from_secs(310);
        let (_x3, pa3) = spake2_client_start(pm.code());
        let (pair_id3, _, _) = pm
            .begin_pair_at(
                "dev-atk".into(),
                "Attacker".into(),
                &hex_encode(&pa3),
                &hex_encode(&[4u8; 16]),
                addr,
                false,
                t_after_5m,
            )
            .unwrap();
        for j in 1..=5 {
            let res = pm
                .verify_pair_code_at(
                    &pair_id3,
                    &bad_proof,
                    addr.ip(),
                    t_after_5m + Duration::from_secs(j),
                )
                .unwrap();
            if j == 5 {
                assert!(matches!(
                    res,
                    PairVerifyOutcome::BadCode {
                        cooldown_secs: Some(900),
                        ..
                    }
                ));
            }
        }

        // After 2-hour monotonic refresh window, failure counters are completely refreshed!
        let t_refreshed = t0 + PAIR_RATE_REFRESH_WINDOW + Duration::from_secs(1);
        let refreshed_code = pm.ensure_fresh_code_at(t_refreshed).to_string();
        let (x_ok, pa_ok) = spake2_client_start(&refreshed_code);
        let cnonce_ok = [5u8; 16];
        let (pair_id_ok, pb_ok_hex, snonce_ok_hex) = pm
            .begin_pair_at(
                "dev-legit".into(),
                "Pixel".into(),
                &hex_encode(&pa_ok),
                &hex_encode(&cnonce_ok),
                addr,
                false,
                t_refreshed,
            )
            .unwrap();
        // Verify 1 wrong attempt doesn't jump to 15m cooldown anymore (counters refreshed!).
        let bad_after_refresh = pm
            .verify_pair_code_at(
                &pair_id_ok,
                &bad_proof,
                addr.ip(),
                t_refreshed + Duration::from_secs(1),
            )
            .unwrap();
        assert!(matches!(
            bad_after_refresh,
            PairVerifyOutcome::BadCode {
                cooldown_secs: None,
                attempts_remaining: 4,
                ..
            }
        ));

        // Now complete valid pairing!
        let _ = (x2, pb2_hex, snonce2_hex);
        let cli_ok = spake2_client_finish(
            &refreshed_code,
            &x_ok,
            &pa_ok,
            &hex_decode(&pb_ok_hex).unwrap(),
            "dev-legit",
            "Pixel",
            &cnonce_ok,
            &hex_decode(&snonce_ok_hex).unwrap(),
        )
        .unwrap();
        let ok = pm
            .verify_pair_code_at(
                &pair_id_ok,
                &hex_encode(&cli_ok.client_proof),
                addr.ip(),
                t_refreshed + Duration::from_secs(2),
            )
            .unwrap();
        assert!(matches!(ok, PairVerifyOutcome::Verified { .. }));
    }

    #[test]
    fn pair_init_map_is_bounded_and_rate_limited() {
        let t0 = Instant::now();
        let mut pm = PairingManager::new_at(t0);
        let (_, pa) = spake2_client_start(pm.code());
        let pa_hex = hex_encode(&pa);

        // From a single IP, at most MAX_PAIR_INITS_PER_IP_PER_MIN allowed in 60s.
        let ip1 = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(10, 0, 0, 2)), 5000);
        for i in 0..MAX_PAIR_INITS_PER_IP_PER_MIN {
            assert!(pm
                .begin_pair_at(
                    format!("d-{i}"),
                    "Phone".into(),
                    &pa_hex,
                    &hex_encode(&[9u8; 16]),
                    ip1,
                    false,
                    t0,
                )
                .is_ok());
        }
        assert!(matches!(
            pm.begin_pair_at(
                "d-over".into(),
                "Phone".into(),
                &pa_hex,
                &hex_encode(&[9u8; 16]),
                ip1,
                false,
                t0,
            ),
            Err(SecurityError::RateLimited(_))
        ));

        // Even across many spoofed IPs, global map + init cap prevents unbounded growth!
        for k in 0..80u8 {
            let spoofed = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(10, 1, 0, k + 1)), 5000);
            let _ = pm.begin_pair_at(
                format!("spoof-{k}"),
                "Bot".into(),
                &pa_hex,
                &hex_encode(&[9u8; 16]),
                spoofed,
                false,
                t0,
            );
        }
        assert!(pm.handshaking.len() <= MAX_ACTIVE_HANDSHAKES);
    }

    #[test]
    fn spoofed_pair_inits_cannot_evict_active_ip_cooldown_and_cross_id_rotation_invalidates() {
        let mut t = Instant::now();
        let mut pm = PairingManager::new_at(t);
        let (_, pa) = spake2_client_start(pm.code());
        let pa_hex = hex_encode(&pa);
        let attacker = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(192, 168, 50, 99)), 40000);

        // Fail 4 times on pair_1, then 1 time on pair_2 -> 5th IP failure rotates code & invalidates pair_2.
        let (p1, _, _) = pm
            .begin_pair_at(
                "d1".into(),
                "Atk".into(),
                &pa_hex,
                &hex_encode(&[1u8; 16]),
                attacker,
                false,
                t,
            )
            .unwrap();
        let bad = hex_encode(&[0x22u8; 32]);
        for _ in 0..4 {
            t += Duration::from_secs(1);
            let res = pm.verify_pair_code_at(&p1, &bad, attacker.ip(), t).unwrap();
            assert!(matches!(res, PairVerifyOutcome::BadCode { pair_invalidated: false, .. }));
        }
        let (p2, _, _) = pm
            .begin_pair_at(
                "d2".into(),
                "Atk".into(),
                &pa_hex,
                &hex_encode(&[2u8; 16]),
                attacker,
                false,
                t,
            )
            .unwrap();
        t += Duration::from_secs(1);
        let res5 = pm.verify_pair_code_at(&p2, &bad, attacker.ip(), t).unwrap();
        assert_eq!(
            res5,
            PairVerifyOutcome::BadCode {
                pair_invalidated: true,
                code_rotated: true,
                attempts_remaining: 0,
                cooldown_secs: Some(30),
            }
        );

        // Flood > MAX_RATE_LIMIT_BUCKETS distinct spoofed IPs across minutes while attacker is still
        // in cooldown or across refresh window; ensure active cooldown bucket is never evicted by 0-fail IPs.
        // Put attacker in 5m cooldown first.
        t += Duration::from_secs(35);
        let (p3, _, _) = pm
            .begin_pair_at(
                "d3".into(),
                "Atk".into(),
                &hex_encode(&spake2_client_start(pm.code()).1),
                &hex_encode(&[3u8; 16]),
                attacker,
                false,
                t,
            )
            .unwrap();
        for _ in 0..5 {
            t += Duration::from_secs(1);
            let _ = pm.verify_pair_code_at(&p3, &bad, attacker.ip(), t).unwrap();
        }
        // Now attacker has a 300s cooldown; flood 300 distinct spoofed IPs over 5 minutes (10s later -> 290s left).
        let t_flood = t + Duration::from_secs(10);
        for i in 0..300u16 {
            let ip = IpAddr::V4(Ipv4Addr::new(10, 2, (i >> 8) as u8, (i & 0xFF) as u8));
            let _ = pm.ensure_ip_bucket(ip, t_flood);
        }
        assert!(pm.ip_rate_limits.len() <= MAX_RATE_LIMIT_BUCKETS);
        assert!(matches!(
            pm.begin_pair_at(
                "d4".into(),
                "Atk".into(),
                &pa_hex,
                &hex_encode(&[4u8; 16]),
                attacker,
                false,
                t_flood,
            ),
            Err(SecurityError::RateLimited(_))
        ));
    }

    #[test]
    fn trust_store_fails_closed_on_corruption_and_never_writes_once_keys_to_disk() {
        let dir = std::env::temp_dir().join(format!(
            "glasspad_trust_sec_{}.json",
            random_session_id()
        ));
        let mut store = TrustStore::load_or_default(&dir);
        assert_eq!(store.mode(), SecurityMode::Free);
        assert!(store.load_error().is_none());

        store.set_mode(SecurityMode::Encrypted).unwrap();
        store
            .upsert_device(
                "perm-dev".into(),
                "Pixel Always".into(),
                Some("192.168.1.5".into()),
                [7u8; 32],
                TrustDuration::Always,
                1000,
            )
            .unwrap();

        // Add a Once device, then trigger another save() via touch_last_seen on perm-dev.
        let once_key = [0x99u8; 32];
        store
            .upsert_device(
                "once-dev".into(),
                "Temp Phone".into(),
                Some("192.168.1.6".into()),
                once_key,
                TrustDuration::Once,
                1001,
            )
            .unwrap();
        store
            .touch_last_seen("perm-dev", Some("192.168.1.5".into()), 1005)
            .unwrap();

        let disk_json = fs::read_to_string(&dir).unwrap();
        assert!(!disk_json.contains("once-dev"), "Once device leaked to disk: {disk_json}");
        assert!(
            !disk_json.contains(&hex_encode(&once_key)),
            "Once key_hex leaked to disk!"
        );
        assert!(disk_json.contains("perm-dev"));

        // Truncate / corrupt the trust file -> load() must error, load_or_default() must fail CLOSED!
        fs::write(&dir, "{\"mode\":\"encry").unwrap();
        assert!(TrustStore::load(&dir).is_err());
        let closed = TrustStore::load_or_default(&dir);
        assert_eq!(closed.mode(), SecurityMode::Encrypted);
        assert!(closed.devices().is_empty());
        assert!(closed.load_error().is_some());

        // Empty file and missing-"mode" JSON object also fail closed!
        fs::write(&dir, "").unwrap();
        let closed_empty = TrustStore::load_or_default(&dir);
        assert_eq!(closed_empty.mode(), SecurityMode::Encrypted);
        assert!(closed_empty.load_error().is_some());

        fs::write(&dir, "{}").unwrap();
        let closed_missing_mode = TrustStore::load_or_default(&dir);
        assert_eq!(closed_missing_mode.mode(), SecurityMode::Encrypted);
        assert!(closed_missing_mode.load_error().is_some());

        // Re-approving a previously Always device as Once removes its persisted entry from disk.
        let mut store2 = TrustStore::load_or_default(&dir);
        store2.set_mode(SecurityMode::Encrypted).unwrap();
        store2
            .upsert_device(
                "perm-dev".into(),
                "Pixel Always".into(),
                Some("192.168.1.5".into()),
                [7u8; 32],
                TrustDuration::Always,
                2000,
            )
            .unwrap();
        assert!(fs::read_to_string(&dir).unwrap().contains("perm-dev"));
        store2
            .upsert_device(
                "perm-dev".into(),
                "Pixel Now Once".into(),
                Some("192.168.1.5".into()),
                [8u8; 32],
                TrustDuration::Once,
                2010,
            )
            .unwrap();
        assert!(!fs::read_to_string(&dir).unwrap().contains("perm-dev"));

        let _ = fs::remove_file(&dir);
        if let Some(parent) = dir.parent() {
            if let Some(fname) = dir.file_name().and_then(|n| n.to_str()) {
                if let Ok(entries) = fs::read_dir(parent) {
                    for entry in entries.flatten() {
                        if let Some(name) = entry.file_name().to_str() {
                            if name.starts_with(fname) {
                                let _ = fs::remove_file(entry.path());
                            }
                        }
                    }
                }
            }
        }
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

    #[test]
    fn cross_pair_id_attempts_remaining_decrements_and_udp_verify_retry_is_idempotent() {
        let mut t = Instant::now();
        let mut pm = PairingManager::new_at(t);
        let addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 77)), 42000);
        let bad = hex_encode(&[0x33u8; 32]);

        // Android creates a fresh pair_id per code submission; attempts_remaining must reflect IP tier: 4 -> 3 -> 2 -> 1 -> 0
        for expected_rem in [4u32, 3, 2, 1] {
            let (_, pa) = spake2_client_start(pm.code());
            let (pid, _, _) = pm
                .begin_pair_at(
                    "dev-phone".into(),
                    "Pixel".into(),
                    &hex_encode(&pa),
                    &hex_encode(&[expected_rem as u8; 16]),
                    addr,
                    false,
                    t,
                )
                .unwrap();
            t += Duration::from_secs(1);
            let res = pm.verify_pair_code_at(&pid, &bad, addr.ip(), t).unwrap();
            assert_eq!(
                res,
                PairVerifyOutcome::BadCode {
                    pair_invalidated: false,
                    code_rotated: false,
                    attempts_remaining: expected_rem,
                    cooldown_secs: None,
                }
            );
        }

        // 5th attempt across new pair_id rotates code and starts 30s cooldown
        let (_, pa5) = spake2_client_start(pm.code());
        let (pid5, _, _) = pm
            .begin_pair_at(
                "dev-phone".into(),
                "Pixel".into(),
                &hex_encode(&pa5),
                &hex_encode(&[5u8; 16]),
                addr,
                false,
                t,
            )
            .unwrap();
        t += Duration::from_secs(1);
        let res5 = pm.verify_pair_code_at(&pid5, &bad, addr.ip(), t).unwrap();
        assert_eq!(
            res5,
            PairVerifyOutcome::BadCode {
                pair_invalidated: true,
                code_rotated: true,
                attempts_remaining: 0,
                cooldown_secs: Some(30),
            }
        );

        // After cooldown, verify that UDP PairVerify retry (when already moved to pending_approvals)
        // is idempotent for matching proof/IP and does not charge failure or reject valid pairing.
        t += Duration::from_secs(35);
        let code = pm.code().to_string();
        let (x, pa_ok) = spake2_client_start(&code);
        let cnonce = [7u8; 16];
        let (pid_ok, pb_hex, snonce_hex) = pm
            .begin_pair_at(
                "dev-phone".into(),
                "Pixel".into(),
                &hex_encode(&pa_ok),
                &hex_encode(&cnonce),
                addr,
                false,
                t,
            )
            .unwrap();
        let cli = spake2_client_finish(
            &code,
            &x,
            &pa_ok,
            &hex_decode(&pb_hex).unwrap(),
            "dev-phone",
            "Pixel",
            &cnonce,
            &hex_decode(&snonce_hex).unwrap(),
        )
        .unwrap();
        let good_proof_hex = hex_encode(&cli.client_proof);

        t += Duration::from_secs(1);
        let first = pm
            .verify_pair_code_at(&pid_ok, &good_proof_hex, addr.ip(), t)
            .unwrap();
        assert_eq!(
            first,
            PairVerifyOutcome::Verified {
                server_proof_hex: hex_encode(&cli.expected_server_proof)
            }
        );

        // Retransmitted PairVerify from same IP with matching proof succeeds idempotently
        t += Duration::from_secs(1);
        let retry = pm
            .verify_pair_code_at(&pid_ok, &good_proof_hex, addr.ip(), t)
            .unwrap();
        assert_eq!(retry, first);

        // Wrong proof or wrong IP on already-pending pair_id is still rejected
        let wrong_retry = pm
            .verify_pair_code_at(&pid_ok, &bad, addr.ip(), t)
            .unwrap();
        assert_eq!(wrong_retry, PairVerifyOutcome::ExpiredOrUnknown);
        assert_eq!(pm.pending_approvals().len(), 1);
    }
}
