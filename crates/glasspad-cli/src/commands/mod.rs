pub mod doctor;
pub mod monitor;
pub mod profile;
pub mod rumble;
pub mod run;
pub mod targets;
pub mod trust;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use crate::adb;
use crate::cli::{AdbAction, Cli, Commands};

pub fn execute(cli: Cli) -> Result<(), String> {
    match cli.command {
        None => run::execute(cli.run_args),
        Some(Commands::Run(args)) => run::execute(args),
        Some(Commands::Doctor(args)) => doctor::execute(args.port),
        Some(Commands::Monitor(args)) => monitor::execute(args),
        Some(Commands::Adb { action }) => execute_adb(action),
        Some(Commands::Profile { action }) => profile::execute(action),
        Some(Commands::Targets) => targets::execute(),
        Some(Commands::RumbleTest(args)) => rumble::execute(args),
        Some(Commands::Trust { action }) => trust::execute(action),
    }
}

fn execute_adb(action: AdbAction) -> Result<(), String> {
    match action {
        AdbAction::Status => {
            if !adb::is_available() {
                return Err("`adb` is not installed or not on PATH.".to_string());
            }
            let devices = adb::list_devices()?;
            println!("ADB Devices:");
            if devices.is_empty() {
                println!("  (none)");
            } else {
                for dev in devices {
                    println!("  - {dev}");
                }
            }
            println!("\nActive `adb reverse` rules:");
            match adb::reverse_list() {
                Ok(rules) if !rules.is_empty() => {
                    for rule in rules {
                        println!("  - {rule}");
                    }
                }
                Ok(_) => println!("  (none)"),
                Err(err) => println!("  (unavailable: {err})"),
            }
            Ok(())
        }
        AdbAction::Forward(args) => {
            adb::reverse_forward(args.port)?;
            println!(
                "ADB reverse active: phone tcp:{} -> PC tcp:{}",
                args.port, args.port
            );
            Ok(())
        }
        AdbAction::Clear(args) => {
            adb::reverse_remove(args.port)?;
            println!("ADB reverse rule removed for tcp:{}", args.port);
            Ok(())
        }
    }
}

pub fn install_ctrlc_flag() -> Arc<AtomicBool> {
    let running = Arc::new(AtomicBool::new(true));
    let flag = Arc::clone(&running);
    let _ = ctrlc::set_handler(move || {
        flag.store(false, Ordering::SeqCst);
    });
    running
}
