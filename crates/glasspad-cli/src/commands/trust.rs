use glasspad_core::{now_unix_secs, parse_duration_str, SecurityMode, TrustStore};

use crate::cli::TrustAction;

pub fn execute(action: TrustAction) -> Result<(), String> {
    let path = TrustStore::default_path();
    let now = now_unix_secs();

    if let TrustAction::Mode { mode } = action {
        let mut store = TrustStore::load_or_default(&path);
        let m: SecurityMode = mode.into();
        store.set_mode(m).map_err(|e| e.to_string())?;
        println!(
            "Security mode saved as: {}",
            match m {
                SecurityMode::Free => "free",
                SecurityMode::Encrypted => "encrypted",
            }
        );
        return Ok(());
    }

    let mut store = TrustStore::load(&path)
        .map_err(|e| format!("Failed to load trust store `{}`: {e}", path.display()))?;

    match action {
        TrustAction::Mode { .. } => unreachable!(),
        TrustAction::List => {
            let mode_str = match store.mode() {
                SecurityMode::Free => "free (open network access)",
                SecurityMode::Encrypted => "encrypted (pairing & trust required)",
            };
            println!("Security Mode: {mode_str}");
            println!("Trust Store:   {}", path.display());
            let devices = store.list_public(now, &[]);
            if devices.is_empty() {
                println!("Trusted Devices: (none)");
            } else {
                println!("Trusted Devices ({}):", devices.len());
                for dev in devices {
                    let status = if !dev.enabled {
                        "disabled"
                    } else if dev.expired {
                        "expired"
                    } else {
                        "active"
                    };
                    let remaining = match dev.remaining_secs {
                        Some(s) if s > 0 => {
                            format!(" ({} left)", glasspad_core::format_duration_human(s))
                        }
                        Some(_) => " (expired)".to_string(),
                        None => String::new(),
                    };
                    println!(
                        "  - {} | id={} | ip={} | trust={}{} | status={}",
                        dev.device_name,
                        dev.device_id,
                        dev.last_ip.as_deref().unwrap_or("-"),
                        dev.duration_label,
                        remaining,
                        status
                    );
                }
            }
            Ok(())
        }
        TrustAction::Enable { device_id } => {
            let changed = store
                .set_enabled(&device_id, true)
                .map_err(|e| e.to_string())?;
            if changed {
                println!("Enabled trusted device `{device_id}`.");
                Ok(())
            } else {
                Err(format!("Device `{device_id}` not found in trust store."))
            }
        }
        TrustAction::Disable { device_id } => {
            let changed = store
                .set_enabled(&device_id, false)
                .map_err(|e| e.to_string())?;
            if changed {
                println!("Disabled trusted device `{device_id}`.");
                Ok(())
            } else {
                Err(format!("Device `{device_id}` not found in trust store."))
            }
        }
        TrustAction::Allow {
            device_id,
            duration,
        } => {
            let parsed = parse_duration_str(&duration).map_err(|e| e.to_string())?;
            let changed = store
                .set_duration(&device_id, parsed, now)
                .map_err(|e| e.to_string())?;
            if changed {
                println!(
                    "Updated trust for `{device_id}` -> {}.",
                    parsed.label()
                );
                Ok(())
            } else {
                Err(format!("Device `{device_id}` not found in trust store."))
            }
        }
        TrustAction::Revoke { device_id } => {
            let removed = store.revoke(&device_id).map_err(|e| e.to_string())?;
            if removed {
                println!("Revoked trusted device `{device_id}`.");
                Ok(())
            } else {
                Err(format!("Device `{device_id}` not found in trust store."))
            }
        }
    }
}
