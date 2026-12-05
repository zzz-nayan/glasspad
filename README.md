# Glasspad

Low-latency Android-to-Windows virtual controller suite powered by **Rust**, **ViGEmBus**, **Tauri**, and **Jetpack Compose**.

Turn an Android phone into a responsive **PlayStation (DualShock 4 / DualSense layout)** or **Xbox Series X|S** gamepad on Windows over **Wi-Fi (UDP)** or **USB (ADB reverse TCP)**.

---

## Features

- **Dual Controller Emulation (ViGEmBus)**
  - **PlayStation mode**: DualShock 4 virtual controller with touchpad + click, segmented ring-quadrant D-Pad (with diagonal roll support), rumble forwarding, and live DS4 lightbar RGB capture.
  - **Xbox mode**: Xbox 360 / XInput virtual controller with asymmetric layout and rumble feedback.
- **Encrypted & Open Connection Modes**
  - **Free mode**: Instant LAN discovery and connection on your local network.
  - **Encrypted mode**: ECDH (P-256) key exchange + **AES-256-GCM** packet encryption, QR code / 6-digit pairing code, and per-device trust management (`Once`, `Always`, or custom duration).
- **Gyro Aiming & Back Paddles**
  - Stream orientation-normalized phone IMU motion to **Right Stick** or **Windows Mouse (`SendInput`)**, with `Always`, `LT/L2`, or `LB/L1` activation, sensitivity, deadzone, and axis inversion.
  - Optional **`P1`–`P4` Back Paddles** remappable to any gamepad button.
- **Per-Layout Customization on Android**
  - Drag, scale (`70%`–`135%`), and adjust opacity (`10%`–`100%`) per control for each controller layout, with 6-level **Undo** and reset.
- **Desktop App & CLI Monitor**
  - **Desktop (`glasspad-desktop`)**: Modular live PS5 & Xbox SVG visualizer, Connections/Help menus, standalone skip-taskbar Settings window, and system tray support.
  - **CLI (`glasspad`)**: Headless host runner, live real-time ASCII controller `monitor` mode (`--layout auto|ps|xbox`), `doctor` diagnostics, profile presets, and `rumble-test`.

---

## Repository Structure

```text
glasspad/
├── crates/
│   ├── glasspad-core/      # Protocol, crypto/pairing, mapping, ViGEmBus backend, engine
│   ├── glasspad-cli/       # CLI runner, ADB helpers, live ASCII controller monitor
│   └── glasspad-desktop/   # Tauri v2 desktop app (Rust backend + vanilla HTML/CSS/JS UI)
├── android/                # Kotlin + Jetpack Compose Android controller client
└── assets/                 # Shared controller icons & transparent PNG assets
```

---

## Prerequisites

- **Windows 10 / 11** with the [ViGEmBus](https://github.com/nefarius/ViGEmBus/releases) virtual gamepad driver installed
- **Rust** toolchain (`cargo`, `rustc`)
- **Android**: JDK 17 + Android SDK (via Android Studio or CLI) to build the APK
- **Optional**: Android Platform Tools (`adb`) for USB wired mode

---

## Quick Start

### 1. Desktop App (Windows)
```powershell
cargo run -p glasspad-desktop
```

### 2. CLI & Live ASCII Monitor
```powershell
# Start virtual controller host (auto-follows phone layout)
cargo run -p glasspad-cli -- --mode auto

# Real-time ASCII controller monitor
cargo run -p glasspad-cli -- monitor --layout auto

# Encrypted mode with terminal QR code
cargo run -p glasspad-cli -- --encrypted

# Check ViGEmBus & system readiness
cargo run -p glasspad-cli -- doctor
```

### 3. Android App
```powershell
cd android
.\gradlew.bat assembleDebug
.\gradlew.bat installDebug
```

For USB wired play without Wi-Fi latency:
1. Enable **USB Debugging** on your Android phone and connect via USB.
2. Click **Connections → USB ADB Tunnel** in the desktop app (or run `glasspad adb forward --port 5555`).
3. Switch the Android app to **USB** mode and tap **CONNECT**.

---

## License

[MIT](LICENSE) © Nayan Keshri
