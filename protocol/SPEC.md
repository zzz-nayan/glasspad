# Glasspad Binary Protocol Specification

All multi-byte integers are **little-endian**.

## 1. Input Packet (`Phone -> PC`) — 16 bytes (Hot Path v1)

| Byte Offset | Size | Type  | Field    | Description |
|-------------|------|-------|----------|-------------|
| `0..2`      | 2    | `[u8; 2]` | Magic    | Fixed header `0x44, 0x53` (`"DS"`) |
| `2..4`      | 2    | `u16` | Buttons  | Bitmask of digital buttons (see below) |
| `4..6`      | 2    | `i16` | LX       | Left stick X axis (`-32768..=32767`, `0` = center) |
| `6..8`      | 2    | `i16` | LY       | Left stick Y axis (`-32768..=32767`, `0` = center) |
| `8..10`     | 2    | `i16` | RX       | Right stick X axis (`-32768..=32767`, `0` = center) |
| `10..12`    | 2    | `i16` | RY       | Right stick Y axis (`-32768..=32767`, `0` = center) |
| `12`        | 1    | `u8`  | L2       | Left trigger (`0..=255`) |
| `13`        | 1    | `u8`  | R2       | Right trigger (`0..=255`) |
| `14..16`    | 2    | `u16` | Sequence | Wrapping `u16` sequence ID for out-of-order drop guard |

### Button Bitmask (`u16`)

| Bit | Mask     | Canonical | Xbox (360 / Series) | PlayStation (DS4 / PS5) | Switch |
|-----|----------|-----------|---------------------|-------------------------|--------|
| 0   | `0x0001` | DpadUp    | D-Pad Up            | D-Pad Up                | D-Pad Up |
| 1   | `0x0002` | DpadDown  | D-Pad Down          | D-Pad Down              | D-Pad Down |
| 2   | `0x0004` | DpadLeft  | D-Pad Left          | D-Pad Left              | D-Pad Left |
| 3   | `0x0008` | DpadRight | D-Pad Right         | D-Pad Right             | D-Pad Right |
| 4   | `0x0010` | Start     | Menu (Start)        | Options                 | `+` |
| 5   | `0x0020` | Select    | View (Back)         | Create (Share)          | `-` |
| 6   | `0x0040` | L3        | Left Stick Click    | L3                      | Left Stick Click |
| 7   | `0x0080` | R3        | Right Stick Click   | R3                      | Right Stick Click |
| 8   | `0x0100` | L1        | LB                  | L1                      | L |
| 9   | `0x0200` | R1        | RB                  | R1                      | R |
| 10  | `0x0400` | Guide     | Xbox Button         | PS Button               | Home |
| 11  | `0x0800` | Capture   | Series Share        | Touchpad Click          | Capture |
| 12  | `0x1000` | South     | A                   | Cross                   | B *(or A w/o swap)* |
| 13  | `0x2000` | East      | B                   | Circle                  | A *(or B w/o swap)* |
| 14  | `0x4000` | West      | X                   | Square                  | Y *(or X w/o swap)* |
| 15  | `0x8000` | North     | Y                   | Triangle                | X *(or Y w/o swap)* |

### Sequence ID Out-of-Order Drop Guard

Packets are compared using wrapping `u16` arithmetic:
- A packet with `seq` is accepted if `seq != last_seq` and `seq.wrapping_sub(last_seq) < 32768`.
- If the client goes idle past the session timeout (default `2s`), `SequenceGuard` resets so a restarted client starting at `seq = 0` is accepted immediately.

---

## 2. Rumble Packet (`PC -> Phone`) — 4 bytes

| Byte Offset | Size | Type | Field | Description |
|-------------|------|------|-------|-------------|
| `0..2`      | 2    | `[u8; 2]` | Magic | Fixed header `0x52, 0x4D` (`"RM"`) |
| `2`         | 1    | `u8` | Large Motor | Low-frequency motor intensity (`0..=255`) |
| `3`         | 1    | `u8` | Small Motor | High-frequency motor intensity (`0..=255`) |

---

## 3. Extended Control Frame (`Phone <-> PC`) — `"GP"` (`0x47, 0x50`)

Reserved framing header for future capabilities (handshake, ping/pong RTT, IMU gyro/accel for Switch/DualSense, battery status) without impacting the 16-byte input hot path:

| Byte Offset | Size | Type | Field | Description |
|-------------|------|------|-------|-------------|
| `0..2`      | 2    | `[u8; 2]` | Magic | `0x47, 0x50` (`"GP"`) |
| `2`         | 1    | `u8` | Version | Protocol extension version (`0x01`) |
| `3`         | 1    | `u8` | Kind | `0x01` = Ping/Pong (`4B`), `0x02` = IMU Sample (`14B`), `0x03` = Handshake (`4B`), `0x04` = Touchpad (`6B`) |
| `4..`       | N    | `[u8]` | Payload | Little-endian payload specific to `Kind` |

### Touchpad Payload (`Kind = 0x04`, 10 bytes total)

| Byte Offset | Size | Type | Field | Description |
|-------------|------|------|-------|-------------|
| `4`         | 1    | `u8` | Flags | Bit 0 = finger active (`1`), Bit 1 = touchpad clicked (`1`) |
| `5`         | 1    | `u8` | Tracking ID | 7-bit touch ID (`0..=127`), incremented on each touch down |
| `6..8`      | 2    | `u16` | X | DS4 touchpad X (`0..=1919`) |
| `8..10`     | 2    | `u16` | Y | DS4 touchpad Y (`0..=942`) |

### Handshake Payload (`Kind = 0x03`, 8 bytes total)

| Byte Offset | Size | Type | Field | Description |
|-------------|------|------|-------|-------------|
| `4`         | 1    | `u8` | Protocol Version | `1` |
| `5`         | 1    | `u8` | Target Hint | `0` = Auto/Keep current, `1` = Xbox (`XInput`), `2` = DualShock 4, `3` = Switch Pro, `4` = DualSense |
| `6..8`      | 2    | `u16` | Features | Bitmask of client capabilities |
