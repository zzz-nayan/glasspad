use glasspad_core::TargetKind;

pub fn execute() -> Result<(), String> {
    println!("Virtual Controller Targets:\n");
    println!("{:<14} {:<18} {:<12} {}", "CLI FLAG", "NAME", "STATUS", "DRIVER");
    println!("{:-<14} {:-<18} {:-<12} {:-<24}", "", "", "", "");

    for target in TargetKind::ALL {
        let status = if target.is_supported_now() {
            "Ready"
        } else {
            "Planned"
        };
        let driver = match target {
            TargetKind::Xbox360 | TargetKind::XboxSeries => "ViGEmBus (XInput)",
            TargetKind::DualShock4 => "ViGEmBus (DS4 HID)",
            TargetKind::DualSense => "Future DualSense HID",
            TargetKind::SwitchPro => "Future Switch Pro HID",
        };
        println!(
            "{:<14} {:<18} {:<12} {}",
            target.as_str().replace("xbox360", "xbox"),
            target.display_name(),
            status,
            driver
        );
    }

    Ok(())
}
