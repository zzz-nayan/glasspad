use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use thiserror::Error;

pub const INPUT_MAGIC: [u8; 2] = [0x44, 0x53];
pub const INPUT_PACKET_LEN: usize = 16;

pub const RUMBLE_MAGIC: [u8; 2] = [0x52, 0x4D];
pub const RUMBLE_PACKET_LEN: usize = 4;

pub const EXT_MAGIC: [u8; 2] = [0x47, 0x50];
pub const EXT_VERSION: u8 = 1;
pub const EXT_HEADER_LEN: usize = 4;
pub const EXT_KIND_AUTH: u8 = 0x10;
pub const MAX_AUTH_JSON_LEN: usize = 4096;

#[derive(Debug, Error, Clone, Copy, PartialEq, Eq)]
pub enum ParseError {
    #[error("invalid packet length: expected {expected}, got {actual}")]
    InvalidLength { expected: usize, actual: usize },
    #[error("invalid magic header: got {0:?}")]
    InvalidMagic([u8; 2]),
    #[error("unsupported extended version: {0}")]
    UnsupportedVersion(u8),
    #[error("unknown extended packet kind: {0}")]
    UnknownExtKind(u8),
    #[error("invalid auth control json payload")]
    InvalidAuthPayload,
    #[error("auth control json payload too large: {actual} bytes (max {max})")]
    AuthPayloadTooLarge { actual: usize, max: usize },
}

/// Zero-copy-parsed 16-byte little-endian input packet (`Phone -> PC`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct InputPacket {
    pub buttons: u16,
    pub lx: i16,
    pub ly: i16,
    pub rx: i16,
    pub ry: i16,
    pub l2: u8,
    pub r2: u8,
    pub sequence: u16,
}

impl InputPacket {
    /// Parses a 16-byte little-endian input packet without heap allocation.
    pub fn parse(buf: &[u8]) -> Result<Self, ParseError> {
        if buf.len() != INPUT_PACKET_LEN {
            return Err(ParseError::InvalidLength {
                expected: INPUT_PACKET_LEN,
                actual: buf.len(),
            });
        }
        if buf[0..2] != INPUT_MAGIC {
            return Err(ParseError::InvalidMagic([buf[0], buf[1]]));
        }

        Ok(Self {
            buttons: u16::from_le_bytes([buf[2], buf[3]]),
            lx: i16::from_le_bytes([buf[4], buf[5]]),
            ly: i16::from_le_bytes([buf[6], buf[7]]),
            rx: i16::from_le_bytes([buf[8], buf[9]]),
            ry: i16::from_le_bytes([buf[10], buf[11]]),
            l2: buf[12],
            r2: buf[13],
            sequence: u16::from_le_bytes([buf[14], buf[15]]),
        })
    }

    /// Encodes this packet into a 16-byte little-endian array.
    pub fn to_bytes(self) -> [u8; INPUT_PACKET_LEN] {
        let mut out = [0u8; INPUT_PACKET_LEN];
        out[0..2].copy_from_slice(&INPUT_MAGIC);
        out[2..4].copy_from_slice(&self.buttons.to_le_bytes());
        out[4..6].copy_from_slice(&self.lx.to_le_bytes());
        out[6..8].copy_from_slice(&self.ly.to_le_bytes());
        out[8..10].copy_from_slice(&self.rx.to_le_bytes());
        out[10..12].copy_from_slice(&self.ry.to_le_bytes());
        out[12] = self.l2;
        out[13] = self.r2;
        out[14..16].copy_from_slice(&self.sequence.to_le_bytes());
        out
    }
}

/// Extended control / telemetry packet kinds (`"GP"` header).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControlPacket {
    Ping { timestamp_ms: u32 },
    Imu {
        gyro_x: i16,
        gyro_y: i16,
        gyro_z: i16,
        accel_x: i16,
        accel_y: i16,
        accel_z: i16,
        sequence: u16,
    },
    Handshake {
        protocol_version: u8,
        target_hint: u8,
        features: u16,
    },
    Touchpad {
        active: bool,
        clicked: bool,
        tracking_id: u8,
        x: u16,
        y: u16,
    },
    ExtraButtons {
        paddles: u8,
    },
}

pub fn ext_payload_len(kind: u8) -> Option<usize> {
    match kind {
        0x01 => Some(4),
        0x02 => Some(14),
        0x03 => Some(4),
        0x04 => Some(6),
        0x05 => Some(2),
        _ => None,
    }
}

/// Variable-length JSON control messages transported inside `"GP"` kind `0x10` frames:
/// `[0x47, 0x50, 0x01, 0x10, len_lo, len_hi, ...json...]`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AuthControlMsg {
    AuthHello {
        device_id: String,
        device_name: String,
        client_nonce_hex: String,
    },
    AuthChallenge {
        mode: String,
        status: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        server_nonce_hex: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        server_proof_hex: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
    },
    AuthVerify {
        device_id: String,
        proof_hex: String,
    },
    AuthResult {
        status: String,
        mode: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        session_id: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        duration_label: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expires_at_unix: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
    },
    PairInit {
        device_id: String,
        device_name: String,
        client_pub_hex: String,
        client_nonce_hex: String,
    },
    PairChallenge {
        pair_id: String,
        server_pub_hex: String,
        server_nonce_hex: String,
    },
    PairVerify {
        pair_id: String,
        proof_hex: String,
    },
    PairPoll {
        pair_id: String,
    },
    PairResult {
        pair_id: String,
        status: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        session_id: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        duration_label: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expires_at_unix: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        server_proof_hex: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
    },
}

pub fn encode_auth_frame(msg: &AuthControlMsg) -> Result<Vec<u8>, ParseError> {
    let json = serde_json::to_vec(msg).map_err(|_| ParseError::InvalidAuthPayload)?;
    if json.len() > MAX_AUTH_JSON_LEN {
        return Err(ParseError::AuthPayloadTooLarge {
            actual: json.len(),
            max: MAX_AUTH_JSON_LEN,
        });
    }
    let len = json.len() as u16;
    let mut out = Vec::with_capacity(6 + json.len());
    out.extend_from_slice(&EXT_MAGIC);
    out.push(EXT_VERSION);
    out.push(EXT_KIND_AUTH);
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(&json);
    Ok(out)
}

pub fn parse_auth_frame(buf: &[u8]) -> Result<AuthControlMsg, ParseError> {
    if buf.len() < 6 {
        return Err(ParseError::InvalidLength {
            expected: 6,
            actual: buf.len(),
        });
    }
    if buf[0..2] != EXT_MAGIC {
        return Err(ParseError::InvalidMagic([buf[0], buf[1]]));
    }
    if buf[2] != EXT_VERSION {
        return Err(ParseError::UnsupportedVersion(buf[2]));
    }
    if buf[3] != EXT_KIND_AUTH {
        return Err(ParseError::UnknownExtKind(buf[3]));
    }
    let json_len = u16::from_le_bytes([buf[4], buf[5]]) as usize;
    if json_len > MAX_AUTH_JSON_LEN || buf.len() != 6 + json_len {
        return Err(ParseError::InvalidLength {
            expected: 6 + json_len,
            actual: buf.len(),
        });
    }
    serde_json::from_slice(&buf[6..6 + json_len]).map_err(|_| ParseError::InvalidAuthPayload)
}

pub fn encode_touchpad(active: bool, clicked: bool, tracking_id: u8, x: u16, y: u16) -> [u8; 10] {
    let flags = (if active { 0x01 } else { 0 }) | (if clicked { 0x02 } else { 0 });
    let xb = x.min(1919).to_le_bytes();
    let yb = y.min(942).to_le_bytes();
    [
        EXT_MAGIC[0],
        EXT_MAGIC[1],
        EXT_VERSION,
        0x04,
        flags,
        tracking_id & 0x7F,
        xb[0],
        xb[1],
        yb[0],
        yb[1],
    ]
}

pub fn encode_handshake(target_hint: u8, features: u16) -> [u8; 8] {
    let f = features.to_le_bytes();
    [EXT_MAGIC[0], EXT_MAGIC[1], EXT_VERSION, 0x03, EXT_VERSION, target_hint, f[0], f[1]]
}

pub fn encode_extra_buttons(paddles: u8) -> [u8; 6] {
    [EXT_MAGIC[0], EXT_MAGIC[1], EXT_VERSION, 0x05, paddles & 0x0F, 0]
}

pub fn encode_imu(
    gyro_x: i16,
    gyro_y: i16,
    gyro_z: i16,
    accel_x: i16,
    accel_y: i16,
    accel_z: i16,
    sequence: u16,
) -> [u8; 18] {
    let gx = gyro_x.to_le_bytes();
    let gy = gyro_y.to_le_bytes();
    let gz = gyro_z.to_le_bytes();
    let ax = accel_x.to_le_bytes();
    let ay = accel_y.to_le_bytes();
    let az = accel_z.to_le_bytes();
    let sq = sequence.to_le_bytes();
    [
        EXT_MAGIC[0],
        EXT_MAGIC[1],
        EXT_VERSION,
        0x02,
        gx[0],
        gx[1],
        gy[0],
        gy[1],
        gz[0],
        gz[1],
        ax[0],
        ax[1],
        ay[0],
        ay[1],
        az[0],
        az[1],
        sq[0],
        sq[1],
    ]
}

/// Unified incoming wire packet decoded from UDP/TCP datagrams.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WirePacket {
    Input(InputPacket),
    Control(ControlPacket),
}

impl WirePacket {
    pub fn parse(buf: &[u8]) -> Result<Self, ParseError> {
        if buf.len() < 2 {
            return Err(ParseError::InvalidLength {
                expected: 2,
                actual: buf.len(),
            });
        }
        match [buf[0], buf[1]] {
            INPUT_MAGIC => Ok(WirePacket::Input(InputPacket::parse(buf)?)),
            EXT_MAGIC => Ok(WirePacket::Control(parse_control(buf)?)),
            magic => Err(ParseError::InvalidMagic(magic)),
        }
    }
}

fn parse_control(buf: &[u8]) -> Result<ControlPacket, ParseError> {
    if buf.len() < EXT_HEADER_LEN {
        return Err(ParseError::InvalidLength {
            expected: EXT_HEADER_LEN,
            actual: buf.len(),
        });
    }
    if buf[0..2] != EXT_MAGIC {
        return Err(ParseError::InvalidMagic([buf[0], buf[1]]));
    }
    if buf[2] != EXT_VERSION {
        return Err(ParseError::UnsupportedVersion(buf[2]));
    }
    match buf[3] {
        0x01 => {
            if buf.len() < 8 {
                return Err(ParseError::InvalidLength {
                    expected: 8,
                    actual: buf.len(),
                });
            }
            Ok(ControlPacket::Ping {
                timestamp_ms: u32::from_le_bytes([buf[4], buf[5], buf[6], buf[7]]),
            })
        }
        0x02 => {
            if buf.len() < 18 {
                return Err(ParseError::InvalidLength {
                    expected: 18,
                    actual: buf.len(),
                });
            }
            Ok(ControlPacket::Imu {
                gyro_x: i16::from_le_bytes([buf[4], buf[5]]),
                gyro_y: i16::from_le_bytes([buf[6], buf[7]]),
                gyro_z: i16::from_le_bytes([buf[8], buf[9]]),
                accel_x: i16::from_le_bytes([buf[10], buf[11]]),
                accel_y: i16::from_le_bytes([buf[12], buf[13]]),
                accel_z: i16::from_le_bytes([buf[14], buf[15]]),
                sequence: u16::from_le_bytes([buf[16], buf[17]]),
            })
        }
        0x03 => {
            if buf.len() < 8 {
                return Err(ParseError::InvalidLength {
                    expected: 8,
                    actual: buf.len(),
                });
            }
            Ok(ControlPacket::Handshake {
                protocol_version: buf[4],
                target_hint: buf[5],
                features: u16::from_le_bytes([buf[6], buf[7]]),
            })
        }
        0x04 => {
            if buf.len() < 10 {
                return Err(ParseError::InvalidLength {
                    expected: 10,
                    actual: buf.len(),
                });
            }
            let flags = buf[4];
            Ok(ControlPacket::Touchpad {
                active: (flags & 0x01) != 0,
                clicked: (flags & 0x02) != 0,
                tracking_id: buf[5] & 0x7F,
                x: u16::from_le_bytes([buf[6], buf[7]]).min(1919),
                y: u16::from_le_bytes([buf[8], buf[9]]).min(942),
            })
        }
        0x05 => {
            if buf.len() < 6 {
                return Err(ParseError::InvalidLength {
                    expected: 6,
                    actual: buf.len(),
                });
            }
            Ok(ControlPacket::ExtraButtons {
                paddles: buf[4] & 0x0F,
            })
        }
        kind => Err(ParseError::UnknownExtKind(kind)),
    }
}

/// Encodes a 4-byte rumble packet (`PC -> Phone`).
pub fn encode_rumble(large_motor: u8, small_motor: u8) -> [u8; RUMBLE_PACKET_LEN] {
    [RUMBLE_MAGIC[0], RUMBLE_MAGIC[1], large_motor, small_motor]
}

/// Wrapping `u16` sequence-ID out-of-order drop guard with automatic idle reset
/// so reconnecting clients restarting at sequence `0` are accepted cleanly.
#[derive(Debug, Clone, Copy)]
pub struct SequenceGuard {
    last_seq: Option<u16>,
    last_seen: Option<Instant>,
    idle_reset: Duration,
}

impl Default for SequenceGuard {
    fn default() -> Self {
        Self::new()
    }
}

impl SequenceGuard {
    pub fn new() -> Self {
        Self::with_idle_reset(Duration::from_secs(2))
    }

    pub fn with_idle_reset(idle_reset: Duration) -> Self {
        Self {
            last_seq: None,
            last_seen: None,
            idle_reset,
        }
    }

    /// Returns `true` if `seq` is newer than the last accepted sequence ID
    /// using wrapping `u16` arithmetic, or if the stream was idle longer than `idle_reset`.
    pub fn accept(&mut self, seq: u16) -> bool {
        self.accept_at(seq, Instant::now())
    }

    pub fn accept_at(&mut self, seq: u16, now: Instant) -> bool {
        if let Some(last) = self.last_seen {
            if now.duration_since(last) >= self.idle_reset {
                self.reset();
            }
        }

        match self.last_seq {
            None => {
                self.last_seq = Some(seq);
                self.last_seen = Some(now);
                true
            }
            Some(prev) => {
                let diff = seq.wrapping_sub(prev);
                if diff != 0 && diff < 32_768 {
                    self.last_seq = Some(seq);
                    self.last_seen = Some(now);
                    true
                } else {
                    false
                }
            }
        }
    }

    pub fn reset(&mut self) {
        self.last_seq = None;
        self.last_seen = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_input_packet() {
        let pkt = InputPacket {
            buttons: 0x1234,
            lx: -12000,
            ly: 32767,
            rx: -32768,
            ry: 42,
            l2: 200,
            r2: 15,
            sequence: 65530,
        };
        let bytes = pkt.to_bytes();
        let parsed = InputPacket::parse(&bytes).expect("valid packet");
        assert_eq!(parsed, pkt);
        assert_eq!(WirePacket::parse(&bytes), Ok(WirePacket::Input(pkt)));
    }

    #[test]
    fn sequence_guard_wrapping_and_idle_reset() {
        let mut guard = SequenceGuard::with_idle_reset(Duration::from_secs(2));
        let t0 = Instant::now();
        assert!(guard.accept_at(65534, t0));
        assert!(guard.accept_at(65535, t0 + Duration::from_millis(10)));
        assert!(!guard.accept_at(65534, t0 + Duration::from_millis(15)));
        assert!(guard.accept_at(0, t0 + Duration::from_millis(20)));
        assert!(!guard.accept_at(65535, t0 + Duration::from_millis(25)));
        assert!(guard.accept_at(500, t0 + Duration::from_millis(30)));

        // Reconnect starting back at 0 after idle timeout
        assert!(guard.accept_at(0, t0 + Duration::from_secs(3)));
    }

    #[test]
    fn parse_control_ping_and_handshake() {
        let mut ping = vec![0x47, 0x50, 0x01, 0x01];
        ping.extend_from_slice(&123456u32.to_le_bytes());
        assert_eq!(
            WirePacket::parse(&ping),
            Ok(WirePacket::Control(ControlPacket::Ping {
                timestamp_ms: 123456
            }))
        );

        let hs = encode_handshake(2, 0x0001);
        assert_eq!(
            WirePacket::parse(&hs),
            Ok(WirePacket::Control(ControlPacket::Handshake {
                protocol_version: 1,
                target_hint: 2,
                features: 0x0001,
            }))
        );

        let tp = encode_touchpad(true, true, 7, 960, 470);
        assert_eq!(
            WirePacket::parse(&tp),
            Ok(WirePacket::Control(ControlPacket::Touchpad {
                active: true,
                clicked: true,
                tracking_id: 7,
                x: 960,
                y: 470,
            }))
        );
    }

    #[test]
    fn auth_frame_omits_null_optionals_and_parses_null_compatibly() {
        let msg = AuthControlMsg::AuthResult {
            status: "ok".to_string(),
            mode: "free".to_string(),
            session_id: None,
            duration_label: None,
            expires_at_unix: None,
            reason: None,
        };
        let frame = encode_auth_frame(&msg).expect("encode");
        let json_str = std::str::from_utf8(&frame[6..]).expect("utf8");
        assert!(!json_str.contains("null"), "unexpected null in {json_str}");
        assert_eq!(parse_auth_frame(&frame), Ok(msg.clone()));

        // Legacy payload with explicit nulls must still decode
        let legacy = br#"{"type":"auth_result","status":"ok","mode":"free","reason":null}"#;
        let mut legacy_frame = vec![EXT_MAGIC[0], EXT_MAGIC[1], EXT_VERSION, EXT_KIND_AUTH];
        legacy_frame.extend_from_slice(&(legacy.len() as u16).to_le_bytes());
        legacy_frame.extend_from_slice(legacy);
        assert_eq!(parse_auth_frame(&legacy_frame), Ok(msg));
    }

    #[test]
    fn encode_auth_frame_rejects_oversized_payload_instead_of_truncating() {
        let oversized = AuthControlMsg::AuthHello {
            device_id: "dev-1".to_string(),
            device_name: "A".repeat(MAX_AUTH_JSON_LEN + 64),
            client_nonce_hex: "00".repeat(16),
        };
        let err = encode_auth_frame(&oversized).unwrap_err();
        assert!(matches!(err, ParseError::AuthPayloadTooLarge { .. }));
    }
}
