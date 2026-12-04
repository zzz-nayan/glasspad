# Glasspad Binary Protocol Specification

All multi-byte integers are **little-endian**.

## 1. Input Packet (`Phone -> PC`) — 16 bytes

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

| Bit | Mask     | Xbox 360 | DualShock 4 |
|-----|----------|----------|-------------|
| 0   | `0x0001` | D-Pad Up | D-Pad Up |
| 1   | `0x0002` | D-Pad Down | D-Pad Down |
| 2   | `0x0004` | D-Pad Left | D-Pad Left |
| 3   | `0x0008` | D-Pad Right | D-Pad Right |
| 4   | `0x0010` | Start | Options |
| 5   | `0x0020` | Back | Share |
| 6   | `0x0040` | L3 (Left Thumb) | L3 |
| 7   | `0x0080` | R3 (Right Thumb) | R3 |
| 8   | `0x0100` | LB | L1 |
| 9   | `0x0200` | RB | R1 |
| 10  | `0x0400` | Guide | PS |
| 11  | `0x0800` | *(reserved)* | Touchpad Click |
| 12  | `0x1000` | A | Cross |
| 13  | `0x2000` | B | Circle |
| 14  | `0x4000` | X | Square |
| 15  | `0x8000` | Y | Triangle |

### Sequence ID Out-of-Order Drop Guard

Packets are compared using wrapping `u16` arithmetic:
- A packet with `seq` is accepted if `seq != last_seq` and `seq.wrapping_sub(last_seq) < 32768`.
- Otherwise it is treated as stale/out-of-order and dropped.

---

## 2. Rumble Packet (`PC -> Phone`) — 4 bytes

| Byte Offset | Size | Type | Field | Description |
|-------------|------|------|-------|-------------|
| `0..2`      | 2    | `[u8; 2]` | Magic | Fixed header `0x52, 0x4D` (`"RM"`) |
| `2`         | 1    | `u8` | Large Motor | Low-frequency motor intensity (`0..=255`) |
| `3`         | 1    | `u8` | Small Motor | High-frequency motor intensity (`0..=255`) |
