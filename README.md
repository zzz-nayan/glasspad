# Glasspad `v1.0.0`

Turn your Android phone into a low-latency **PlayStation (DualSense / DualShock 4)** or **Xbox Series X|S** controller for your Windows PC — with gyro aiming, rumble feedback, back paddles, and custom button layouts.

---

## Download & Install (1-Click)

### 1. Windows PC
[**Download GlasspadSetup-win64.exe**](https://github.com/zzz-nayan/glasspad/releases/latest/download/GlasspadSetup-win64.exe)

Double-click to install — no coding tools or scripts required. Inside setup you can pick:
- **Full Suite** — Glasspad Desktop app + `glasspad` CLI
- **Desktop Only** — Glasspad Desktop app
- **CLI Only** — just `glasspad.exe` added to your `PATH`

*(Setup also checks for the ViGEmBus controller driver, creates shortcuts, and opens port `5555` for Wi-Fi.)*

> **Want only the CLI via terminal?**
> ```powershell
> irm https://raw.githubusercontent.com/zzz-nayan/glasspad/main/scripts/install-cli.ps1 | iex
> ```
> Or download [**glasspad-cli-win64.zip**](https://github.com/zzz-nayan/glasspad/releases/latest/download/glasspad-cli-win64.zip) directly.

### 2. Android Phone
[**Download glasspad-android.apk**](https://github.com/zzz-nayan/glasspad/releases/latest/download/glasspad-android.apk)

Download the APK on your phone, tap to install, open **Glasspad**, and tap **CONNECT** — it auto-discovers your PC over Wi-Fi.

---

## What's Included

- **PlayStation & Xbox Emulation**: Switch freely between PS5 DualSense (with live touchpad + lightbar) and Xbox Series X|S layouts.
- **Zero-Setup Wi-Fi + Optional Encrypted Pairing**: Play instantly on your home Wi-Fi, or switch to **Encrypted** mode to pair with a QR scan / 6-digit code (`AES-256-GCM`).
- **Gyro Aiming & Rumble**: Use your phone's gyroscope as Right Stick or Mouse aim, and feel PC controller rumble directly on your phone.
- **Customizable Touch Controls & Back Paddles**: Drag, resize, and adjust button opacity (`10%`–`100%`) per layout with 6-step Undo, plus optional `P1`–`P4` rear paddles.
- **Desktop Visualizer & CLI ASCII Monitor**: Live PS5/Xbox SVG visualizer in the tray app, or run `glasspad monitor` right in your terminal.

---

<details>
<summary>Optional: Wired USB Mode (Zero Developer Mode Required)</summary>

1. Plug your phone into your PC via USB.
2. In the Android app, tap **SWITCH TO USB** → tap **OPEN USB TETHERING** and flip **USB Tethering** ON (opens the exact screen in 1 tap).
3. Tap **CONNECT** — Glasspad automatically detects your PC over the USB cable.

</details>

<details>
<summary>For Developers: Building from Source</summary>

### Prerequisites
- Windows 10/11 + [ViGEmBus](https://github.com/nefarius/ViGEmBus/releases)
- Rust toolchain (`cargo`, `rustc`)
- JDK 17 + Android SDK (for APK builds)

### Commands
```powershell
# Desktop App
cargo run -p glasspad-desktop

# CLI & Live ASCII Monitor
cargo run -p glasspad-cli -- monitor

# Build Windows Installer & CLI Zip into dist/
.\scripts\build-installer.ps1

# Build Android Release APK
cd android
.\gradlew.bat assembleRelease
```

</details>

## License

[MIT](LICENSE) © zzz-nayan
