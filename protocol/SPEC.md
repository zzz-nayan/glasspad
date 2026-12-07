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
| `3`         | 1    | `u8` | Kind | `0x01` = Ping/Pong (`4B`), `0x02` = IMU Sample (`14B`), `0x03` = Handshake (`4B`), `0x04` = Touchpad (`6B`), `0x05` = Extra Buttons (`2B`), `0x10` = Auth & Pairing JSON (`2B len + JSON`) |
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

### Extra Buttons / Back Paddles Payload (`Kind = 0x05`, 6 bytes total)

| Byte Offset | Size | Type | Field | Description |
|-------------|------|------|-------|-------------|
| `4`         | 1    | `u8` | Paddles | Low 4 bits (`0..=3`) = P1..P4 back paddle bitmask (`bit 0 = P1`, `bit 1 = P2`, `bit 2 = P3`, `bit 3 = P4`) |
| `5`         | 1    | `u8` | Reserved | `0x00` |

### Auth & Pairing Control Frame (`Kind = 0x10`, variable length)

Carries UTF-8 JSON control messages for Free/Encrypted mode negotiation, trusted reconnect, SPAKE2 pairing, and PC-initiated disconnects:

| Byte Offset | Size | Type | Field | Description |
|-------------|------|------|-------|-------------|
| `0..2`      | 2    | `[u8; 2]` | Magic | `0x47, 0x50` (`"GP"`) |
| `2`         | 1    | `u8` | Version | `0x01` |
| `3`         | 1    | `u8` | Kind | `0x10` (`EXT_KIND_AUTH`) |
| `4..6`      | 2    | `u16` | JsonLen | Payload byte length (`<= 4096`; larger payloads MUST be rejected, never truncated) |
| `6..6+JsonLen` | `JsonLen` | `[u8]` | JSON | Tagged JSON object (`"type"` discriminator) |

Supported `"type"` messages:
- `auth_hello` (`device_id`, `device_name`, `client_nonce_hex`) — Client initiates session; host returns `auth_result(status="ok", mode="free")` in Free mode or `auth_challenge` in Encrypted mode.
- `auth_challenge` (`mode`, `status`, optional `server_nonce_hex`, `server_proof_hex`, `reason`) — `status="verify"` for trusted devices (HMAC-SHA256 challenge using stored 32-byte key) or `"pair_required"`.
- `auth_verify` (`device_id`, `proof_hex`) — Client mutual-auth HMAC proof (`"glasspad-cli"`).
- `auth_result` (`status`, `mode`, optional `session_id`, `duration_label`, `expires_at_unix`, `reason`) — `status` is `"ok"`, `"pair_required"`, or `"disconnected"` (sent when PC switches security modes or revokes a connected device).
- `pair_init` (`device_id`, `device_name`, `client_pub_hex`, `client_nonce_hex`) — Initiates SPAKE2 (RFC 9382 over NIST P-256) with blinded ephemeral point `pA = x*G + w*M`.
- `pair_challenge` (`pair_id`, `server_pub_hex`, `server_nonce_hex`) — Host responds with `pB = y*G + w*N` (server confirmation MAC is withheld until `pair_verify`).
- `pair_verify` (`pair_id`, `proof_hex`) — Client submits confirmation MAC `cA` derived from SPAKE2 transcript `TT`. Limited to 5 failed attempts per `pair_id` before invalidation + code rotation + progressive monotonic rate-limiting.
- `pair_poll` (`pair_id`) — Client polls for approval status while awaiting PC user confirmation.
- `pair_result` (`pair_id`, `status`, optional `session_id`, `duration_label`, `expires_at_unix`, `server_proof_hex`, `reason`) — `status` is `"pending_approval"`, `"approved"`, `"bad_code"`, `"denied"`, `"expired"`, `"free_mode"`, or `"error"`. Both `"pending_approval"` and `"approved"` include `server_proof_hex` (`cB`) so the client mutually authenticates the host before trusting the derived session key.

---

## 4. Encrypted Hot-Path Frame (`Phone <-> PC`) — `"GE"` (`0x47, 0x45`)

In Encrypted mode, all gameplay (`"DS"`), extended control (`"GP"` kinds `0x01..=0x05`), rumble (`"RM"`), and active-session disconnect frames are wrapped inside an AES-256-GCM encrypted `"GE"` frame:

| Byte Offset | Size | Type | Field | Description |
|-------------|------|------|-------|-------------|
| `0..2`      | 2    | `[u8; 2]` | Magic | `0x47, 0x45` (`"GE"`) |
| `2..6`      | 4    | `u32` | Session ID | Non-zero active session identifier issued upon `auth_result`/`pair_result` |
| `6..14`     | 8    | `u64` | Counter | Strictly positive (`>= 1`) per-direction monotonic counter |
| `14..16`    | 2    | `u16` | CipherLen | Length of `Ciphertext + Tag` in bytes (`>= 16`) |
| `16..16+CipherLen` | `CipherLen` | `[u8]` | AEAD Payload | AES-256-GCM ciphertext followed by 16-byte authentication tag |

### Nonce, AAD, and Replay Protection

- **Key**: 256-bit session key derived via SPAKE2 (`SHA-256("glasspad-session-v2" || Ke || client_nonce || server_nonce)`).
- **12-byte GCM Nonce**: `direction_tag(4) || counter_le(8)`, where `direction_tag` is `"P2PC"` (`0x50, 0x32, 0x50, 0x43`) for Phone -> PC and `"PC2P"` (`0x50, 0x43, 0x32, 0x50`) for PC -> Phone.
- **AAD**: Exact 16-byte `"GE"` frame header (`bytes 0..16`).
- **Replay Window**: 64-packet sliding bitmask (`counter >= 1`) checked read-only before decryption and updated **only after** AES-256-GCM tag verification succeeds.

---

## 5. Pairing QR URI Format

`glasspad://pair?host=<host>&port=<port>&code=<6_digits>`

- IPv6 `<host>` values are enclosed in square brackets (e.g., `host=[fe80::1]`).
