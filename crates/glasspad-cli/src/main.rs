use std::io::{self, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use clap::{Parser, ValueEnum};
use glasspad_core::{
    detect_lan_ipv4, ControllerMode, GamepadState, NetConfig, NetHandle, ProfileMapping,
    RumblePacket, VigemController,
};

#[derive(Debug, Clone, Copy, ValueEnum)]
enum CliMode {
    Xbox,
    Ds4,
}

impl From<CliMode> for ControllerMode {
    fn from(value: CliMode) -> Self {
        match value {
            CliMode::Xbox => ControllerMode::Xbox360,
            CliMode::Ds4 => ControllerMode::DualShock4,
        }
    }
}

#[derive(Debug, Parser)]
#[command(name = "glasspad", about = "Glasspad headless virtual gamepad receiver")]
struct Args {
    /// UDP & TCP listen port
    #[arg(long, default_value_t = 5555)]
    port: u16,

    /// Virtual controller target mode
    #[arg(long, value_enum, default_value_t = CliMode::Xbox)]
    mode: CliMode,

    /// Radial inner deadzone (0.0..0.95)
    #[arg(long, default_value_t = 0.08)]
    deadzone: f32,
}

fn main() {
    let args = Args::parse();
    let mode: ControllerMode = args.mode.into();

    let running = Arc::new(AtomicBool::new(true));
    {
        let running = Arc::clone(&running);
        let _ = ctrlc::set_handler(move || {
            running.store(false, Ordering::SeqCst);
        });
    }

    let (rumble_tx, rumble_rx) = mpsc::channel::<RumblePacket>();
    let mut controller = match VigemController::connect(mode, Some(rumble_tx)) {
        Ok(c) => c,
        Err(err) => {
            eprintln!("Error: {err}");
            eprintln!("Make sure ViGEmBus driver is installed on Windows.");
            std::process::exit(1);
        }
    };

    let config = NetConfig {
        udp_port: args.port,
        tcp_port: args.port,
    };
    let (mut net, input_rx) = match NetHandle::start(config) {
        Ok(res) => res,
        Err(err) => {
            eprintln!("Failed to bind port {}: {err}", args.port);
            std::process::exit(1);
        }
    };

    let lan_ip = detect_lan_ipv4()
        .map(|ip| ip.to_string())
        .unwrap_or_else(|| "unknown".to_string());
    println!("Glasspad CLI listening on UDP 0.0.0.0:{} & TCP 127.0.0.1:{}", args.port, args.port);
    println!("LAN IPv4: {lan_ip} | Mode: {} | Deadzone: {:.2}", mode.as_str(), args.deadzone);
    println!("Press Ctrl+C to stop.\n");

    let profile = ProfileMapping {
        deadzone: args.deadzone,
        ..Default::default()
    };

    let mut pkt_count: u64 = 0;
    let mut last_tick = Instant::now();

    while running.load(Ordering::Relaxed) {
        while let Ok(rumble) = rumble_rx.try_recv() {
            net.send_rumble(rumble.large_motor, rumble.small_motor);
        }

        match input_rx.recv_timeout(Duration::from_millis(50)) {
            Ok(received) => {
                let state = GamepadState::from_packet(received.packet, &profile);
                if let Err(err) = controller.update(&state) {
                    eprintln!("\nViGEm update error: {err}");
                }
                pkt_count += 1;
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }

        let elapsed = last_tick.elapsed();
        if elapsed >= Duration::from_secs(1) {
            let rate = (pkt_count as f64 / elapsed.as_secs_f64()).round() as u64;
            let client_str = net
                .active_client()
                .map(|c| format!("{:?} {}", c.transport, c.addr))
                .unwrap_or_else(|| "waiting...".to_string());
            print!("\rRate: {rate:>4} pkt/s | Client: {client_str:<28}");
            let _ = io::stdout().flush();
            pkt_count = 0;
            last_tick = Instant::now();
        }
    }

    println!("\nShutting down Glasspad...");
    net.shutdown();
    drop(controller);
}
