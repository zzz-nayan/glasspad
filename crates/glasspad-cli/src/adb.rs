use std::process::Command;

pub fn is_available() -> bool {
    Command::new("adb")
        .arg("version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

pub fn list_devices() -> Result<Vec<String>, String> {
    let stdout = run_adb(&["devices"])?;
    let devices = stdout
        .lines()
        .skip(1)
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(ToString::to_string)
        .collect();
    Ok(devices)
}

pub fn reverse_list() -> Result<Vec<String>, String> {
    let stdout = run_adb(&["reverse", "--list"])?;
    let rules = stdout
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(ToString::to_string)
        .collect();
    Ok(rules)
}

pub fn reverse_forward(port: u16) -> Result<(), String> {
    let spec = format!("tcp:{port}");
    run_adb(&["reverse", &spec, &spec])?;
    Ok(())
}

pub fn reverse_remove(port: u16) -> Result<(), String> {
    let spec = format!("tcp:{port}");
    run_adb(&["reverse", "--remove", &spec])?;
    Ok(())
}

fn run_adb(args: &[&str]) -> Result<String, String> {
    let output = Command::new("adb")
        .args(args)
        .output()
        .map_err(|e| format!("failed to run `adb`: {e}"))?;

    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();

    if output.status.success() {
        Ok(stdout)
    } else {
        let msg = if stderr.is_empty() { stdout } else { stderr };
        Err(format!("`adb {}` failed: {msg}", args.join(" ")))
    }
}
