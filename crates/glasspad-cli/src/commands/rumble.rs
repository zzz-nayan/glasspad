use std::sync::atomic::Ordering;
use std::thread;
use std::time::Duration;

use glasspad_core::backend::mock::MockBackend;
use glasspad_core::{
    detect_lan_ipv4, CoreEngine, FeedbackEvent, MappingProfile, NetConfig, NetHandle, TargetKind,
};

use crate::cli::RumbleTestArgs;
use crate::commands::install_ctrlc_flag;

pub fn execute(args: RumbleTestArgs) -> Result<(), String> {
    let (net, event_rx) = NetHandle::start(NetConfig::on_port(args.port))
        .map_err(|e| format!("failed to bind port {}: {e}", args.port))?;
    let mut engine = CoreEngine::start_with_parts(
        net,
        event_rx,
        Box::new(MockBackend::new(TargetKind::XboxSeries)),
        MappingProfile::default(),
    );

    let running = install_ctrlc_flag();
    let lan_ip = detect_lan_ipv4()
        .map(|ip| ip.to_string())
        .unwrap_or_else(|| "unknown".to_string());

    println!(
        "Waiting for phone connection on UDP {} / TCP {} (LAN IPv4: {lan_ip})...",
        engine.udp_local_addr(),
        engine.tcp_local_addr()
    );

    while running.load(Ordering::Relaxed) {
        let snap = engine.snapshot();
        if let Some(client) = snap.client {
            println!(
                "Client detected ({:?} {}). Sending rumble pulse (large={}, small={}, {}ms)...",
                client.transport, client.addr, args.large, args.small, args.duration_ms
            );
            engine.send_feedback(FeedbackEvent::Rumble {
                large_motor: args.large,
                small_motor: args.small,
            });
            thread::sleep(Duration::from_millis(args.duration_ms));
            engine.send_feedback(FeedbackEvent::Rumble {
                large_motor: 0,
                small_motor: 0,
            });
            thread::sleep(Duration::from_millis(60));
            println!("Rumble test complete.");
            engine.shutdown();
            return Ok(());
        }
        thread::sleep(Duration::from_millis(50));
    }

    println!("Cancelled.");
    engine.shutdown();
    Ok(())
}
