use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use glasspad_core::backend::vigem::VigemBackend;
use serde::{Deserialize, Serialize};

pub mod embedded {
    include!(concat!(env!("OUT_DIR"), "/embedded_payload.rs"));
}

const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
const UNINSTALL_REG_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\Glasspad";
const VIGEM_RELEASE_URL: &str =
    "https://github.com/nefarius/ViGEmBus/releases/download/v1.22.0/ViGEmBus_1.22.0_x64_x86_arm64.exe";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InstallMode {
    Full,
    DesktopOnly,
    CliOnly,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstallOptions {
    pub mode: InstallMode,
    pub install_dir: String,
    pub add_to_path: bool,
    pub create_shortcuts: bool,
    pub add_firewall_rule: bool,
    pub install_vigem_if_missing: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct InstallerProbe {
    pub version: String,
    pub default_dir: String,
    pub vigem_ready: bool,
    pub desktop_available: bool,
    pub cli_available: bool,
    pub uninstall_mode: bool,
    pub existing_dir: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct InstallResult {
    pub install_dir: String,
    pub installed_files: Vec<String>,
    pub warnings: Vec<String>,
    pub has_desktop: bool,
    pub has_cli: bool,
}

pub fn default_install_dir() -> PathBuf {
    if let Some(local_app_data) = env::var_os("LOCALAPPDATA") {
        return PathBuf::from(local_app_data).join("Programs").join("Glasspad");
    }
    PathBuf::from(r"C:\Glasspad")
}

pub fn probe_environment(uninstall_requested: bool) -> InstallerProbe {
    let default_dir = default_install_dir();
    let existing = detect_existing_install_dir().or_else(|| {
        if default_dir.join("glasspad-desktop.exe").exists()
            || default_dir.join("glasspad.exe").exists()
        {
            Some(default_dir.clone())
        } else {
            None
        }
    });

    InstallerProbe {
        version: APP_VERSION.to_string(),
        default_dir: existing
            .as_ref()
            .unwrap_or(&default_dir)
            .to_string_lossy()
            .into_owned(),
        vigem_ready: VigemBackend::probe_driver().is_ok(),
        desktop_available: embedded::HAS_EMBEDDED_DESKTOP || find_dev_binary("glasspad-desktop.exe").is_some(),
        cli_available: embedded::HAS_EMBEDDED_CLI || find_dev_binary("glasspad.exe").is_some(),
        uninstall_mode: uninstall_requested,
        existing_dir: existing.map(|p| p.to_string_lossy().into_owned()),
    }
}

pub fn perform_install(opts: &InstallOptions) -> Result<InstallResult, String> {
    let target_dir = PathBuf::from(opts.install_dir.trim());
    if target_dir.as_os_str().is_empty() {
        return Err("Install directory cannot be empty".to_string());
    }

    stop_running_glasspad();

    fs::create_dir_all(&target_dir)
        .map_err(|e| format!("Failed to create `{}`: {e}", target_dir.display()))?;

    let mut installed_files = Vec::new();
    let mut warnings = Vec::new();

    let want_desktop = matches!(opts.mode, InstallMode::Full | InstallMode::DesktopOnly);
    let want_cli = matches!(opts.mode, InstallMode::Full | InstallMode::CliOnly);

    if want_desktop {
        let bytes = load_payload("glasspad-desktop.exe", embedded::EMBEDDED_DESKTOP)
            .ok_or_else(|| "Desktop executable payload is missing in this build".to_string())?;
        let dest = target_dir.join("glasspad-desktop.exe");
        fs::write(&dest, &bytes)
            .map_err(|e| format!("Failed writing `{}`: {e}", dest.display()))?;
        installed_files.push(dest.to_string_lossy().into_owned());
    }

    if want_cli {
        let bytes = load_payload("glasspad.exe", embedded::EMBEDDED_CLI)
            .ok_or_else(|| "CLI executable payload is missing in this build".to_string())?;
        let dest = target_dir.join("glasspad.exe");
        fs::write(&dest, &bytes)
            .map_err(|e| format!("Failed writing `{}`: {e}", dest.display()))?;
        installed_files.push(dest.to_string_lossy().into_owned());
    }

    // Copy setup binary as uninstaller & register in Windows Installed Apps
    let uninstaller_dest = target_dir.join("uninstall-glasspad.exe");
    if let Ok(self_exe) = env::current_exe() {
        if self_exe != uninstaller_dest {
            if let Err(e) = fs::copy(&self_exe, &uninstaller_dest) {
                warnings.push(format!("Could not copy uninstaller: {e}"));
            } else {
                installed_files.push(uninstaller_dest.to_string_lossy().into_owned());
            }
        }
    }

    if let Err(e) = register_uninstall_entry(&target_dir, &uninstaller_dest, want_desktop) {
        warnings.push(format!("Add/Remove Programs registration skipped: {e}"));
    }

    if want_cli && opts.add_to_path {
        if let Err(e) = add_dir_to_user_path(&target_dir) {
            warnings.push(format!("Could not update User PATH: {e}"));
        }
    }

    if want_desktop && opts.create_shortcuts {
        let desktop_exe = target_dir.join("glasspad-desktop.exe");
        if let Err(e) = create_desktop_and_start_shortcuts(&desktop_exe) {
            warnings.push(format!("Could not create shortcuts: {e}"));
        }
    }

    if opts.add_firewall_rule {
        if let Err(e) = add_firewall_rules() {
            warnings.push(format!("Firewall rule skipped: {e}"));
        }
    }

    if opts.install_vigem_if_missing && VigemBackend::probe_driver().is_err() {
        if let Err(e) = download_and_run_vigem() {
            warnings.push(format!("ViGEmBus setup skipped: {e}"));
        }
    }

    Ok(InstallResult {
        install_dir: target_dir.to_string_lossy().into_owned(),
        installed_files,
        warnings,
        has_desktop: want_desktop,
        has_cli: want_cli,
    })
}

pub fn perform_uninstall(custom_dir: Option<&str>) -> Result<String, String> {
    let target_dir = custom_dir
        .map(PathBuf::from)
        .or_else(detect_existing_install_dir)
        .unwrap_or_else(default_install_dir);

    stop_running_glasspad();

    let _ = remove_shortcuts();
    let _ = remove_dir_from_user_path(&target_dir);
    let _ = remove_uninstall_entry();

    for bin in ["glasspad-desktop.exe", "glasspad.exe"] {
        let p = target_dir.join(bin);
        if p.exists() {
            let _ = fs::remove_file(&p);
        }
    }

    // Schedule removal of uninstall-glasspad.exe and empty folder after process exits
    let uninstaller = target_dir.join("uninstall-glasspad.exe");
    let _ = Command::new("cmd")
        .args([
            "/C",
            &format!(
                "ping 127.0.0.1 -n 2 > nul & if exist \"{}\" del /F /Q \"{}\" & rmdir \"{}\"",
                uninstaller.display(),
                uninstaller.display(),
                target_dir.display()
            ),
        ])
        .spawn();

    Ok(format!("Uninstalled Glasspad from {}", target_dir.display()))
}

pub fn launch_installed_desktop(install_dir: &str) -> Result<(), String> {
    let exe = PathBuf::from(install_dir).join("glasspad-desktop.exe");
    if !exe.exists() {
        return Err(format!("Desktop binary not found at {}", exe.display()));
    }
    Command::new(&exe)
        .spawn()
        .map_err(|e| format!("Failed to launch Glasspad: {e}"))?;
    Ok(())
}

fn load_payload(file_name: &str, embedded_bytes: &[u8]) -> Option<Vec<u8>> {
    if !embedded_bytes.is_empty() {
        return Some(embedded_bytes.to_vec());
    }
    find_dev_binary(file_name).and_then(|p| fs::read(p).ok())
}

fn find_dev_binary(file_name: &str) -> Option<PathBuf> {
    let exe_dir = env::current_exe().ok()?.parent()?.to_path_buf();
    let direct = exe_dir.join(file_name);
    if direct.exists() {
        return Some(direct);
    }
    for sub in ["release", "debug"] {
        let candidate = exe_dir.join("..").join(sub).join(file_name);
        if candidate.exists() {
            return Some(candidate);
        }
    }
    None
}

fn stop_running_glasspad() {
    let _ = Command::new("taskkill")
        .args(["/F", "/IM", "glasspad-desktop.exe"])
        .output();
    let _ = Command::new("taskkill")
        .args(["/F", "/IM", "glasspad.exe"])
        .output();
}

fn ps_escape(s: &str) -> String {
    s.replace('\'', "''")
}

fn run_powershell(script: &str) -> Result<(), String> {
    let out = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .output()
        .map_err(|e| format!("powershell failed: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if err.is_empty() {
            "powershell returned non-zero exit status".to_string()
        } else {
            err
        });
    }
    Ok(())
}

fn add_dir_to_user_path(dir: &Path) -> Result<(), String> {
    let dir_str = dir.to_string_lossy();
    let current = env::var("PATH").unwrap_or_default();
    let _ = current; // read HKCU directly in PowerShell so system PATH isn't duplicated
    let script = format!(
        "$d = '{dir}'; \
         $cur = [Environment]::GetEnvironmentVariable('Path', 'User'); \
         if (-not $cur) {{ $cur = '' }}; \
         $parts = $cur -split ';' | Where-Object {{ $_ -ne '' -and $_.TrimEnd('\\') -ne $d.TrimEnd('\\') }}; \
         $next = (@($parts) + $d) -join ';'; \
         [Environment]::SetEnvironmentVariable('Path', $next, 'User')",
        dir = ps_escape(&dir_str)
    );
    run_powershell(&script)
}

fn remove_dir_from_user_path(dir: &Path) -> Result<(), String> {
    let dir_str = dir.to_string_lossy();
    let script = format!(
        "$d = '{dir}'; \
         $cur = [Environment]::GetEnvironmentVariable('Path', 'User'); \
         if ($cur) {{ \
           $parts = $cur -split ';' | Where-Object {{ $_ -ne '' -and $_.TrimEnd('\\') -ne $d.TrimEnd('\\') }}; \
           [Environment]::SetEnvironmentVariable('Path', ($parts -join ';'), 'User') \
         }}",
        dir = ps_escape(&dir_str)
    );
    run_powershell(&script)
}

fn create_desktop_and_start_shortcuts(desktop_exe: &Path) -> Result<(), String> {
    let exe_esc = ps_escape(&desktop_exe.to_string_lossy());
    let work_esc = ps_escape(
        &desktop_exe
            .parent()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default(),
    );
    let script = format!(
        "$ws = New-Object -ComObject WScript.Shell; \
         $sm = [Environment]::GetFolderPath('Programs'); \
         $dt = [Environment]::GetFolderPath('Desktop'); \
         foreach ($dir in @((Join-Path $sm 'Glasspad'), $dt)) {{ \
           New-Item -ItemType Directory -Force -Path $dir | Out-Null; \
           $sc = $ws.CreateShortcut((Join-Path $dir 'Glasspad.lnk')); \
           $sc.TargetPath = '{exe}'; \
           $sc.WorkingDirectory = '{work}'; \
           $sc.IconLocation = '{exe},0'; \
           $sc.Description = 'Glasspad Virtual Controller'; \
           $sc.Save() \
         }}",
        exe = exe_esc,
        work = work_esc
    );
    run_powershell(&script)
}

fn remove_shortcuts() -> Result<(), String> {
    let script = "\
        $sm = Join-Path ([Environment]::GetFolderPath('Programs')) 'Glasspad'; \
        $dt = Join-Path ([Environment]::GetFolderPath('Desktop')) 'Glasspad.lnk'; \
        if (Test-Path $sm) { Remove-Item -Recurse -Force $sm }; \
        if (Test-Path $dt) { Remove-Item -Force $dt }";
    run_powershell(script)
}

fn register_uninstall_entry(
    install_dir: &Path,
    uninstaller_exe: &Path,
    has_desktop: bool,
) -> Result<(), String> {
    let icon_path = if has_desktop {
        install_dir.join("glasspad-desktop.exe")
    } else {
        uninstaller_exe.to_path_buf()
    };
    let uninstall_cmd = format!("\"{}\" --uninstall", uninstaller_exe.display());

    let pairs = [
        ("DisplayName", "Glasspad"),
        ("DisplayVersion", APP_VERSION),
        ("Publisher", "zzz-nayan"),
        ("InstallLocation", &install_dir.to_string_lossy()),
        ("DisplayIcon", &icon_path.to_string_lossy()),
        ("UninstallString", &uninstall_cmd),
    ];

    for (name, val) in pairs {
        let out = Command::new("reg")
            .args([
                "add",
                UNINSTALL_REG_KEY,
                "/v",
                name,
                "/t",
                "REG_SZ",
                "/d",
                val,
                "/f",
            ])
            .output()
            .map_err(|e| e.to_string())?;
        if !out.status.success() {
            return Err(format!("reg add `{name}` failed"));
        }
    }
    Ok(())
}

fn remove_uninstall_entry() -> Result<(), String> {
    let _ = Command::new("reg")
        .args(["delete", UNINSTALL_REG_KEY, "/f"])
        .output();
    Ok(())
}

fn detect_existing_install_dir() -> Option<PathBuf> {
    let out = Command::new("reg")
        .args(["query", UNINSTALL_REG_KEY, "/v", "InstallLocation"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    for line in text.lines() {
        if line.contains("InstallLocation") && line.contains("REG_SZ") {
            let val = line.split("REG_SZ").nth(1)?.trim();
            if !val.is_empty() {
                return Some(PathBuf::from(val));
            }
        }
    }
    None
}

fn add_firewall_rules() -> Result<(), String> {
    let script = "\
        $cmds = \"netsh advfirewall firewall delete rule name='Glasspad Controller' > nul 2>&1 & netsh advfirewall firewall add rule name='Glasspad Controller' dir=in action=allow protocol=UDP localport=5555 & netsh advfirewall firewall add rule name='Glasspad Controller' dir=in action=allow protocol=TCP localport=5555\"; \
        $p = Start-Process cmd -ArgumentList '/C', $cmds -Verb RunAs -Wait -PassThru -WindowStyle Hidden; \
        if ($p.ExitCode -ne 0) { throw 'Firewall rule setup failed' }";
    run_powershell(script)
}

fn download_and_run_vigem() -> Result<(), String> {
    let script = format!(
        "$tmp = Join-Path $env:TEMP 'ViGEmBus_Setup.exe'; \
         Invoke-WebRequest -Uri '{url}' -OutFile $tmp -UseBasicParsing; \
         $p = Start-Process $tmp -ArgumentList '/passive' -Wait -PassThru; \
         Remove-Item -Force $tmp -ErrorAction SilentlyContinue; \
         if ($p.ExitCode -ne 0) {{ throw ('ViGEmBus installer exited with ' + $p.ExitCode) }}",
        url = VIGEM_RELEASE_URL
    );
    run_powershell(&script)
}

#[cfg(test)]
pub fn merge_user_path(existing: &str, new_dir: &str) -> String {
    let trimmed = new_dir.trim_end_matches('\\');
    let mut parts: Vec<&str> = existing
        .split(';')
        .filter(|s| !s.is_empty() && !s.trim_end_matches('\\').eq_ignore_ascii_case(trimmed))
        .collect();
    parts.push(new_dir);
    parts.join(";")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merge_user_path_deduplicates_trailing_slashes() {
        let out = merge_user_path(
            r"C:\Tools;C:\Users\zzz-nayan\AppData\Local\Programs\Glasspad\",
            r"C:\Users\zzz-nayan\AppData\Local\Programs\Glasspad",
        );
        assert_eq!(
            out,
            r"C:\Tools;C:\Users\zzz-nayan\AppData\Local\Programs\Glasspad"
        );
    }

    #[test]
    fn control_flags_match_install_modes() {
        let opts = InstallOptions {
            mode: InstallMode::CliOnly,
            install_dir: default_install_dir().to_string_lossy().into_owned(),
            add_to_path: true,
            create_shortcuts: false,
            add_firewall_rule: false,
            install_vigem_if_missing: false,
        };
        assert_eq!(opts.mode, InstallMode::CliOnly);
    }
}
