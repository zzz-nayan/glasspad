use std::io::{self, BufRead, Write};
use std::sync::atomic::Ordering;
use std::thread;
use std::time::Duration;

use glasspad_core::backend::mock::MockBackend;
use glasspad_core::{
    detect_lan_ipv4, parse_duration_str, CoreEngine, NetConfig, NetHandle, PendingApprovalInfo,
    SecurityMode, TargetKind, TargetPolicy, TrustDuration, TrustStore,
};
use serde_json::json;

use crate::adb;
use crate::cli::RunArgs;
use crate::commands::{install_ctrlc_flag, profile::load_profile_or_preset};

pub fn execute(args: RunArgs) -> Result<(), String> {
    let target: TargetKind = args.mode.into();
    let mut mapping = load_profile_or_preset(args.profile.as_deref(), args.preset)?;

    if let Some(dz) = args.deadzone {
        mapping.left_stick.inner_deadzone = dz;
        mapping.right_stick.inner_deadzone = dz;
    }
    if let Some(mode) = args.gyro_aim {
        mapping.gyro.mode = mode.into();
    }
    if let Some(sens) = args.gyro_sens {
        mapping.gyro.sensitivity = sens.clamp(0.2, 4.0);
    }
    if let Some(act) = args.gyro_activation {
        mapping.gyro.activation = act.into();
    }

    let mut adb_active = false;
    if args.adb {
        adb::reverse_forward(args.port)?;
        adb_active = true;
    }

    let net_cfg = NetConfig::on_port(args.port);
    let mut engine = if args.dry_run {
        let (net, event_rx) = NetHandle::start(net_cfg)
            .map_err(|e| format!("failed to bind port {}: {e}", args.port))?;
        CoreEngine::start_with_factory_and_trust(
            net,
            event_rx,
            Box::new(MockBackend::new(target)),
            None,
            TargetPolicy::Fixed(target),
            mapping.clone(),
            TrustStore::default_path(),
        )
    } else {
        CoreEngine::start(net_cfg, target, mapping.clone()).map_err(|err| {
            if adb_active {
                let _ = adb::reverse_remove(args.port);
            }
            format!("{err}\nHint: Verify ViGEmBus is installed (`glasspad doctor`), or test with `--dry-run`.")
        })?
    };

    if args.encrypted {
        engine
            .set_security_mode(SecurityMode::Encrypted)
            .map_err(|e| e.to_string())?;
    } else if let Some(sec) = args.security {
        engine
            .set_security_mode(sec.into())
            .map_err(|e| e.to_string())?;
    }

    let running = install_ctrlc_flag();
    let lan_ip = detect_lan_ipv4()
        .map(|ip| ip.to_string())
        .unwrap_or_else(|| "unknown".to_string());

    let mut last_printed_code = String::new();
    let initial_sec = engine.security_snapshot();

    if let Some(err) = engine.trust_store_error() {
        if !args.json {
            eprintln!("Warning: trust store failed to load ({err}); failing closed to Encrypted mode.");
        }
    }

    if !args.json {
        println!(
            "Glasspad listening on UDP {} & TCP {}{}",
            engine.udp_local_addr(),
            engine.tcp_local_addr(),
            if args.dry_run { " [DRY-RUN]" } else { "" }
        );
        println!(
            "LAN IPv4: {lan_ip} | Target: {} | Profile: {} (dz {:.2}) | Security: {}{}",
            target.display_name(),
            mapping.name,
            mapping.left_stick.inner_deadzone,
            match initial_sec.mode {
                SecurityMode::Free => "Free (Open)",
                SecurityMode::Encrypted => "Encrypted (AES-256-GCM)",
            },
            if adb_active { " | ADB reverse active" } else { "" }
        );
        if initial_sec.mode == SecurityMode::Encrypted {
            print_pairing_banner(&engine, args.no_qr);
            last_printed_code = initial_sec.pairing_code.clone();
        }
        println!("Press Ctrl+C to stop.\n");
    }

    while running.load(Ordering::Relaxed) {
        thread::sleep(Duration::from_millis(250));
        let snap = engine.snapshot();
        let sec = engine.security_snapshot();

        if sec.mode == SecurityMode::Encrypted
            && !args.json
            && sec.pairing_code != last_printed_code
        {
            println!("\n[Pairing code rotated]");
            print_pairing_banner(&engine, args.no_qr);
            last_printed_code = sec.pairing_code.clone();
        }

        if !sec.pending_approvals.is_empty() && !args.json {
            for pending in &sec.pending_approvals {
                handle_terminal_approval(&engine, pending);
            }
        }

        if args.json {
            let line = json!({
                "target": snap.target.as_str(),
                "connected": snap.connected,
                "client": snap.client.map(|c| c.addr.to_string()),
                "connected_device_name": sec.connected_device_name,
                "security_mode": sec.mode,
                "pairing_code": if sec.mode == SecurityMode::Encrypted { Some(&sec.pairing_code) } else { None },
                "pending_approvals": sec.pending_approvals,
                "rate_hz": snap.packet_rate_hz,
                "dropped": snap.dropped_packets,
                "buttons": snap.latest_state.buttons,
                "lx": snap.latest_state.lx,
                "ly": snap.latest_state.ly,
                "rx": snap.latest_state.rx,
                "ry": snap.latest_state.ry,
                "lt": snap.latest_state.lt,
                "rt": snap.latest_state.rt,
            });
            println!("{line}");
        } else {
            let client_str = match (snap.client, sec.connected_device_name) {
                (Some(c), Some(name)) => format!("{name} ({})", c.addr.ip()),
                (Some(c), None) => format!("{:?} {}", c.transport, c.addr),
                _ => "waiting...".to_string(),
            };
            print!(
                "\rRate: {:>4} pkt/s | Drop: {:>3} | Client: {:<28} | LS({:>6},{:>6}) BTNS:0x{:08x}",
                snap.packet_rate_hz,
                snap.dropped_packets,
                client_str,
                snap.latest_state.lx,
                snap.latest_state.ly,
                snap.latest_state.buttons
            );
            let _ = io::stdout().flush();
        }
    }

    if !args.json {
        println!("\nShutting down Glasspad...");
    }
    engine.shutdown();
    if adb_active {
        let _ = adb::reverse_remove(args.port);
    }
    Ok(())
}

fn print_pairing_banner(engine: &CoreEngine, no_qr: bool) {
    let (code, uri, qr) = engine.pair_terminal_qr();
    println!();
    println!("================ ENCRYPTED PAIRING ================");
    println!("  Pairing Code : {code}  (expires in 10m)");
    println!("  Pair URI     : {uri}");
    if !no_qr && !qr.is_empty() {
        println!("{qr}");
    }
    println!("===================================================");
}

fn handle_terminal_approval(engine: &CoreEngine, pending: &PendingApprovalInfo) {
    println!();
    println!(
        "\n[PAIRING REQUEST] \"{}\" (id: {}) from {} via {}",
        pending.device_name, pending.device_id, pending.remote_ip, pending.transport
    );

    let stdin = io::stdin();
    let mut lines = stdin.lock().lines();
    loop {
        print!("Approve? [o]nce / [a]lways / [t] custom (e.g. 20h, 3d) / [d]eny: ");
        let _ = io::stdout().flush();
        let Some(Ok(raw)) = lines.next() else {
            engine.deny_pending_device(&pending.pair_id);
            println!("Denied `{}`.", pending.device_name);
            return;
        };
        let choice = raw.trim().to_ascii_lowercase();
        let resolution = match choice.as_str() {
            "o" | "once" => Some(TrustDuration::Once),
            "a" | "always" => Some(TrustDuration::Always),
            "d" | "deny" | "n" | "no" => {
                engine.deny_pending_device(&pending.pair_id);
                println!("Denied `{}`.", pending.device_name);
                return;
            }
            "t" | "time" | "custom" => {
                print!("Enter trust duration (e.g. 20h, 3d, 5 days): ");
                let _ = io::stdout().flush();
                let Some(Ok(dur_raw)) = lines.next() else {
                    engine.deny_pending_device(&pending.pair_id);
                    return;
                };
                match parse_duration_str(&dur_raw) {
                    Ok(d) => Some(d),
                    Err(_) => {
                        println!("Invalid duration `{}`. Try `20h` or `3d`.", dur_raw.trim());
                        None
                    }
                }
            }
            other => match parse_duration_str(other) {
                Ok(d) => Some(d),
                Err(_) => {
                    println!("Unknown choice `{other}`.");
                    None
                }
            },
        };

        if let Some(duration) = resolution {
            match engine.approve_pending_device(&pending.pair_id, duration) {
                Ok(true) => println!(
                    "Approved `{}` ({}).",
                    pending.device_name,
                    duration.label()
                ),
                Ok(false) => println!("Pairing request already expired."),
                Err(err) => println!("Failed to approve: {err}"),
            }
            return;
        }
    }
}
