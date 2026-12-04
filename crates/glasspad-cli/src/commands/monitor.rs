use std::io::{self, Write};
use std::sync::atomic::Ordering;
use std::thread;
use std::time::Duration;

use glasspad_core::backend::mock::MockBackend;
use glasspad_core::{
    detect_lan_ipv4, CanonicalButton, CoreEngine, MappingProfile, NetConfig, NetHandle, TargetKind,
};

use crate::cli::{MonitorArgs, PresetKind};
use crate::commands::{install_ctrlc_flag, profile::load_profile_or_preset};

pub fn execute(args: MonitorArgs) -> Result<(), String> {
    let mapping = if args.raw {
        MappingProfile::with_deadzone(0.0)
    } else {
        load_profile_or_preset(args.profile.as_deref(), PresetKind::Default)?
    };

    let (net, event_rx) = NetHandle::start(NetConfig::on_port(args.port))
        .map_err(|e| format!("failed to bind port {}: {e}", args.port))?;
    let mut engine = CoreEngine::start_with_parts(
        net,
        event_rx,
        Box::new(MockBackend::new(TargetKind::XboxSeries)),
        mapping,
    );

    let running = install_ctrlc_flag();
    let lan_ip = detect_lan_ipv4()
        .map(|ip| ip.to_string())
        .unwrap_or_else(|| "unknown".to_string());

    println!(
        "Glasspad Monitor (no ViGEmBus) on UDP {} & TCP {}",
        engine.udp_local_addr(),
        engine.tcp_local_addr()
    );
    println!("LAN IPv4: {lan_ip} | Mode: {} | Ctrl+C to quit\n", if args.raw { "RAW" } else { "MAPPED" });

    while running.load(Ordering::Relaxed) {
        thread::sleep(Duration::from_millis(60));
        let snap = engine.snapshot();
        let st = snap.latest_state;
        let pressed: Vec<&'static str> = CanonicalButton::ALL
            .iter()
            .copied()
            .filter(|b| st.is_pressed(*b))
            .map(button_label)
            .collect();
        let btns = if pressed.is_empty() {
            "-".to_string()
        } else {
            pressed.join("+")
        };

        print!(
            "\r{:>4}Hz | LS({:>6},{:>6}) RS({:>6},{:>6}) LT:{:>3} RT:{:>3} | Btns: {:<24}",
            snap.packet_rate_hz, st.lx, st.ly, st.rx, st.ry, st.lt, st.rt, btns
        );
        let _ = io::stdout().flush();
    }

    println!("\nMonitor stopped.");
    engine.shutdown();
    Ok(())
}

fn button_label(btn: CanonicalButton) -> &'static str {
    match btn {
        CanonicalButton::DpadUp => "UP",
        CanonicalButton::DpadDown => "DN",
        CanonicalButton::DpadLeft => "LT",
        CanonicalButton::DpadRight => "RT",
        CanonicalButton::Start => "START",
        CanonicalButton::Select => "BACK",
        CanonicalButton::L3 => "L3",
        CanonicalButton::R3 => "R3",
        CanonicalButton::L1 => "L1",
        CanonicalButton::R1 => "R1",
        CanonicalButton::Guide => "GUIDE",
        CanonicalButton::Capture => "CAP",
        CanonicalButton::South => "A",
        CanonicalButton::East => "B",
        CanonicalButton::West => "X",
        CanonicalButton::North => "Y",
        CanonicalButton::Paddle1 => "P1",
        CanonicalButton::Paddle2 => "P2",
        CanonicalButton::Paddle3 => "P3",
        CanonicalButton::Paddle4 => "P4",
    }
}
