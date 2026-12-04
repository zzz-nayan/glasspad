use std::net::{TcpListener, UdpSocket};

use glasspad_core::backend::vigem::VigemBackend;
use glasspad_core::detect_lan_ipv4;

use crate::adb;

pub fn execute(port: u16) -> Result<(), String> {
    println!("Glasspad System Doctor\n");

    let lan_ip = detect_lan_ipv4()
        .map(|ip| ip.to_string())
        .unwrap_or_else(|| "not detected (check Wi-Fi/Ethernet)".to_string());
    println!("[INFO] LAN IPv4 Address : {lan_ip}");

    match UdpSocket::bind(("0.0.0.0", port)) {
        Ok(_) => println!("[ OK ] UDP 0.0.0.0:{port}  : available"),
        Err(e) => println!("[FAIL] UDP 0.0.0.0:{port}  : {e}"),
    }

    match TcpListener::bind(("127.0.0.1", port)) {
        Ok(_) => println!("[ OK ] TCP 127.0.0.1:{port}: available"),
        Err(e) => println!("[FAIL] TCP 127.0.0.1:{port}: {e}"),
    }

    match VigemBackend::probe_driver() {
        Ok(()) => println!("[ OK ] ViGEmBus Driver   : installed and reachable"),
        Err(e) => {
            println!("[FAIL] ViGEmBus Driver   : {e}");
            println!("       -> Install Nefarius ViGEmBus driver on Windows for Xbox/DS4 emulation.");
        }
    }

    if adb::is_available() {
        match adb::list_devices() {
            Ok(devs) if devs.is_empty() => {
                println!("[WARN] ADB               : available, no devices connected");
            }
            Ok(devs) => {
                println!("[ OK ] ADB               : {} device(s) attached", devs.len());
                for d in devs {
                    println!("       -> {d}");
                }
            }
            Err(e) => println!("[WARN] ADB               : {e}"),
        }
    } else {
        println!("[WARN] ADB               : `adb` not found on PATH (optional, only needed for USB mode)");
    }

    Ok(())
}
