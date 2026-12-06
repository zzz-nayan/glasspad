# Glasspad

Turn your Android phone into a low-latency PlayStation (DualSense / DualShock 4) or Xbox Series X|S controller for Windows.

<table>
  <tr>
    <td align="center">
      <img src="assets/desktop.png" alt="Desktop" width="520" />
    </td>
    <td rowspan="2" align="center" valign="middle">
      <img src="assets/phone-home.jpg" alt="Phone Home" width="265" />
    </td>
  </tr>
  <tr>
    <td align="center">
      <img src="assets/phone-layout.jpg" alt="Phone Layout" width="520" />
    </td>
  </tr>
</table>

## Features

- **PS5 & Xbox emulation:** Switch between DualSense (including touchpad and lightbar) and Xbox Series X|S layouts.
- **Wi-Fi & USB:** Auto-discovers your PC over local Wi-Fi, or connects over USB tethering without ADB or Developer Mode.
- **Optional encryption:** Pair via QR code or 6-digit PIN using AES-256-GCM encryption.
- **Gyro & rumble:** Map your phone's gyroscope to the right stick or mouse, with PC controller rumble forwarded back to your phone.
- **Custom touch layouts:** Move, resize, and change opacity for buttons per layout (with undo support), plus optional P1–P4 back paddles.
- **Desktop app & CLI:** Includes a system tray app with a live controller visualizer, and a standalone CLI (`glasspad monitor`) for the terminal.

## Setup

### Windows

Download and run [**GlasspadSetup-win64.exe**](https://github.com/zzz-nayan/glasspad/releases/latest/download/GlasspadSetup-win64.exe).

During setup, you can install the full suite, the desktop app only, or just the CLI. The installer checks for the [ViGEmBus](https://github.com/nefarius/ViGEmBus/releases) driver and opens port `5555` for Wi-Fi discovery.

If you only want the CLI via PowerShell:

```powershell
irm https://raw.githubusercontent.com/zzz-nayan/glasspad/main/scripts/install-cli.ps1 | iex
```

You can also grab the standalone archive directly: [**glasspad-cli-win64.zip**](https://github.com/zzz-nayan/glasspad/releases/latest/download/glasspad-cli-win64.zip).

### Android

Download and install [**glasspad-android.apk**](https://github.com/zzz-nayan/glasspad/releases/latest/download/glasspad-android.apk).

With both devices on the same Wi-Fi network, open Glasspad and tap **Connect**.

### Wired USB Mode

If you want to connect over USB instead of Wi-Fi:

1. Plug your phone into your PC.
2. In the Android app, tap **Switch to USB** -> **Open USB Tethering** and enable **USB Tethering**.
3. Tap **Connect**.

## Building from Source

### Requirements

- Windows 10/11 with ViGEmBus
- Rust toolchain (`cargo`, `rustc`)
- JDK 17+ and Android SDK (for Android builds)

```powershell
# Run the desktop app
cargo run -p glasspad-desktop

# Run the CLI ASCII monitor
cargo run -p glasspad-cli -- monitor

# Build the Windows installer and CLI zip (outputs to dist/)
.\scripts\build-installer.ps1

# Build the Android release APK
cd android
.\gradlew.bat assembleRelease
```

## License

MIT © zzz-nayan
