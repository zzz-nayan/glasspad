use thiserror::Error;

pub const INPUT_MAGIC: [u8; 2] = [0x44, 0x53];
pub const INPUT_PACKET_LEN: usize = 16;

pub const RUMBLE_MAGIC: [u8; 2] = [0x52, 0x4D];
pub const RUMBLE_PACKET_LEN: usize = 4;

#[derive(Debug, Error, Clone, Copy, PartialEq, Eq)]
pub enum ParseError {
    #[error("invalid packet length: expected {INPUT_PACKET_LEN}, got {0}")]
    InvalidLength(usize),
    #[error("invalid magic header: expected {INPUT_MAGIC:?}, got {0:?}")]
    InvalidMagic([u8; 2]),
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
            return Err(ParseError::InvalidLength(buf.len()));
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

/// Encodes a 4-byte rumble packet (`PC -> Phone`).
pub fn encode_rumble(large_motor: u8, small_motor: u8) -> [u8; RUMBLE_PACKET_LEN] {
    [RUMBLE_MAGIC[0], RUMBLE_MAGIC[1], large_motor, small_motor]
}

/// Wrapping `u16` sequence-ID out-of-order drop guard.
#[derive(Debug, Default, Clone, Copy)]
pub struct SequenceGuard {
    last_seq: Option<u16>,
}

impl SequenceGuard {
    pub fn new() -> Self {
        Self { last_seq: None }
    }

    /// Returns `true` if `seq` is newer than the last accepted sequence ID
    /// using wrapping `u16` arithmetic, updating internal state when accepted.
    pub fn accept(&mut self, seq: u16) -> bool {
        match self.last_seq {
            None => {
                self.last_seq = Some(seq);
                true
            }
            Some(prev) => {
                let diff = seq.wrapping_sub(prev);
                if diff != 0 && diff < 32_768 {
                    self.last_seq = Some(seq);
                    true
                } else {
                    false
                }
            }
        }
    }

    pub fn reset(&mut self) {
        self.last_seq = None;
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
    }

    #[test]
    fn sequence_guard_wrapping() {
        let mut guard = SequenceGuard::new();
        assert!(guard.accept(65534));
        assert!(guard.accept(65535));
        assert!(!guard.accept(65534)); // stale
        assert!(guard.accept(0)); // wrapped forward
        assert!(!guard.accept(65535)); // stale across wrap
        assert!(guard.accept(1));
    }
}
