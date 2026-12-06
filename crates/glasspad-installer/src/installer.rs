use std::env;
use std::ffi::c_void;
use std::fs;
use std::io;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::Duration;

use glasspad_core::backend::vigem::VigemBackend;
use serde::{Deserialize, Serialize};
use windows::core::{w, HRESULT, Interface, GUID, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, ERROR_CANCELLED, HANDLE, HWND};
use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
use windows::Win32::Storage::FileSystem::{GetLongPathNameW, WIN32_FIND_DATAW};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IPersistFile,
    CLSCTX_ALL, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, STGM_READ,
};
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetExitCodeProcess, OpenProcessToken, WaitForSingleObject,
};
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, FOLDERID_Programs, FileOpenDialog, IFileOpenDialog, IShellItem,
    IShellLinkW, SHChangeNotify, SHCreateItemFromParsingName, SHGetKnownFolderPath,
    ShellExecuteExW, ShellLink, FOS_FORCEFILESYSTEM, FOS_PATHMUSTEXIST, FOS_PICKFOLDERS,
    KF_FLAG_DEFAULT, SEE_MASK_NOCLOSEPROCESS, SHCNE_UPDATEDIR, SHCNF_PATHW, SHELLEXECUTEINFOW,
    SIGDN_FILESYSPATH, SLGP_RAWPATH,
};
use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;

pub mod embedded {
    include!(concat!(env!("OUT_DIR"), "/embedded_payload.rs"));
}

const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const UNINSTALL_REG_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\Glasspad";
const FIREWALL_RULE_UDP: &str = "Glasspad Controller (UDP)";
const FIREWALL_RULE_TCP: &str = "Glasspad Controller (TCP)";
const FIREWALL_RULE_LEGACY: &str = "Glasspad Controller";
const VIGEM_RELEASE_URL: &str =
    "https://github.com/nefarius/ViGEmBus/releases/download/v1.22.0/ViGEmBus_1.22.0_x64_x86_arm64.exe";

fn default_true() -> bool {
    true
}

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
    #[serde(default = "default_true")]
    pub create_shortcuts: bool,
    #[serde(default = "default_true")]
    pub create_desktop_shortcut: bool,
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
pub struct InstallProgress {
    pub percent: u8,
    pub stage: String,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct InstallResult {
    pub install_dir: String,
    pub installed_files: Vec<String>,
    pub warnings: Vec<String>,
    pub has_desktop: bool,
    pub has_cli: bool,
    pub start_menu_shortcut: bool,
    pub desktop_shortcut: bool,
    pub path_updated: bool,
    pub firewall_status: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FirewallOutcome {
    AlreadyActive,
    Configured,
    Skipped(String),
}

/// Normalizes a Windows path string:
/// - strips surrounding quotes/whitespace and `\\?\` / `\\?\UNC\` extended prefixes
/// - converts `/` to `\`
/// - repairs drive-relative paths like `D:apps/foo` into `D:\apps\foo`
/// - collapses redundant separators and resolves `.` / `..` lexically without `\\?\`
pub fn normalize_windows_path(raw: &str) -> String {
    let mut s = raw.trim();
    if (s.starts_with('"') && s.ends_with('"') && s.len() >= 2)
        || (s.starts_with('\'') && s.ends_with('\'') && s.len() >= 2)
    {
        s = s[1..s.len() - 1].trim();
    } else {
        s = s.trim_matches('"').trim();
    }
    if s.is_empty() {
        return String::new();
    }

    let mut replaced = s.replace('/', "\\");

    if replaced.len() >= 8 && replaced[..8].eq_ignore_ascii_case(r"\\?\UNC\") {
        replaced = format!(r"\\{}", &replaced[8..]);
    } else if let Some(rest) = replaced.strip_prefix(r"\\?\") {
        replaced = rest.to_string();
    }

    let bytes = replaced.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        let drive = (bytes[0] as char).to_ascii_uppercase();
        let tail = if bytes.len() == 2 {
            ""
        } else if bytes[2] == b'\\' {
            &replaced[3..]
        } else {
            &replaced[2..]
        };
        let parts = normalize_segments(tail, false);
        return if parts.is_empty() {
            format!("{drive}:\\")
        } else {
            format!("{drive}:\\{}", parts.join("\\"))
        };
    }

    if let Some(unc_tail) = replaced.strip_prefix(r"\\") {
        let parts: Vec<&str> = unc_tail.split('\\').filter(|seg| !seg.is_empty()).collect();
        if parts.len() >= 2 {
            let server = parts[0];
            let share = parts[1];
            let joined_rest = parts[2..].join("\\");
            let rest = normalize_segments(&joined_rest, false);
            return if rest.is_empty() {
                format!(r"\\{server}\{share}")
            } else {
                format!(r"\\{server}\{share}\{}", rest.join("\\"))
            };
        }
        return format!(r"\\{}", parts.join("\\"));
    }

    let parts = normalize_segments(&replaced, true);
    parts.join("\\")
}

fn normalize_segments<'a>(input: &'a str, keep_leading_parent: bool) -> Vec<&'a str> {
    let mut stack: Vec<&'a str> = Vec::new();
    for seg in input.split('\\') {
        match seg {
            "" | "." => {}
            ".." => {
                if let Some(last) = stack.last() {
                    if *last != ".." {
                        stack.pop();
                        continue;
                    }
                }
                if keep_leading_parent {
                    stack.push("..");
                }
            }
            _ => stack.push(seg),
        }
    }
    stack
}

fn is_rooted_windows_path(norm: &str) -> bool {
    let bytes = norm.as_bytes();
    let is_drive = bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && bytes[2] == b'\\';
    if is_drive {
        return true;
    }
    if let Some(rest) = norm.strip_prefix(r"\\") {
        let mut parts = rest.split('\\').filter(|s| !s.is_empty());
        return parts.next().is_some() && parts.next().is_some();
    }
    false
}

fn has_invalid_windows_chars(norm: &str) -> bool {
    let rest = if norm.len() >= 3 && norm.as_bytes()[1] == b':' && norm.as_bytes()[2] == b'\\' {
        &norm[3..]
    } else if let Some(unc) = norm.strip_prefix(r"\\") {
        unc
    } else {
        norm
    };
    rest.chars()
        .any(|c| matches!(c, '<' | '>' | '"' | '|' | '?' | '*' | ':') || c.is_control())
}

pub fn resolve_install_dir(raw: &str, allow_relative: bool) -> Result<PathBuf, String> {
    let norm = normalize_windows_path(raw);
    if norm.is_empty() {
        return Err("Destination folder cannot be empty.".to_string());
    }
    if has_invalid_windows_chars(&norm) {
        return Err("Destination folder contains invalid Windows path characters.".to_string());
    }
    if is_rooted_windows_path(&norm) {
        return Ok(PathBuf::from(norm));
    }
    if allow_relative {
        let cwd = env::current_dir()
            .map_err(|e| format!("Could not determine current directory: {e}"))?;
        let joined = normalize_windows_path(&cwd.join(&norm).to_string_lossy());
        return Ok(PathBuf::from(joined));
    }
    Err("Enter a full folder path including a drive letter (e.g. D:\\apps\\glasspad).".to_string())
}

pub fn default_install_dir() -> PathBuf {
    if let Some(local_app_data) = env::var_os("LOCALAPPDATA") {
        let p = PathBuf::from(local_app_data).join("Programs").join("Glasspad");
        return PathBuf::from(normalize_windows_path(&p.to_string_lossy()));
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
        default_dir: normalize_windows_path(
            &existing
                .as_ref()
                .unwrap_or(&default_dir)
                .to_string_lossy(),
        ),
        vigem_ready: VigemBackend::probe_driver().is_ok(),
        desktop_available: embedded::HAS_EMBEDDED_DESKTOP
            || find_dev_binary("glasspad-desktop.exe").is_some(),
        cli_available: embedded::HAS_EMBEDDED_CLI || find_dev_binary("glasspad.exe").is_some(),
        uninstall_mode: uninstall_requested,
        existing_dir: existing.map(|p| normalize_windows_path(&p.to_string_lossy())),
    }
}

pub fn pick_install_folder(
    parent_hwnd: isize,
    current_dir: Option<&str>,
) -> Result<Option<String>, String> {
    let initial = current_dir
        .map(normalize_windows_path)
        .filter(|s| !s.is_empty())
        .and_then(|s| find_existing_ancestor(Path::new(&s)))
        .or_else(|| {
            env::var_os("LOCALAPPDATA")
                .map(|p| PathBuf::from(p).join("Programs"))
                .filter(|p| p.is_dir())
        });

    with_sta_com(move || unsafe {
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_ALL)
            .map_err(|e| format!("Failed to open folder picker: {e}"))?;

        dialog
            .SetOptions(FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST)
            .map_err(|e| format!("Failed configuring folder picker: {e}"))?;
        let _ = dialog.SetTitle(w!("Select Install Folder"));
        let _ = dialog.SetOkButtonLabel(w!("Select Folder"));

        if let Some(init_path) = initial {
            let wide = to_wide(&normalize_windows_path(&init_path.to_string_lossy()));
            if let Ok(item) = SHCreateItemFromParsingName::<_, _, IShellItem>(
                PCWSTR(wide.as_ptr()),
                None,
            ) {
                let _ = dialog.SetFolder(&item);
            }
        }

        let owner = (parent_hwnd != 0).then_some(HWND(parent_hwnd as *mut c_void));
        match dialog.Show(owner) {
            Ok(()) => {
                let item = dialog
                    .GetResult()
                    .map_err(|e| format!("Failed reading selected folder: {e}"))?;
                let pwstr = item
                    .GetDisplayName(SIGDN_FILESYSPATH)
                    .map_err(|e| format!("Failed resolving folder path: {e}"))?;
                let raw = pwstr
                    .to_string()
                    .map_err(|e| format!("Invalid folder path string: {e}"))?;
                CoTaskMemFree(Some(pwstr.0 as *const c_void));
                Ok(Some(normalize_windows_path(&raw)))
            }
            Err(err) if err.code() == HRESULT::from_win32(ERROR_CANCELLED.0) => Ok(None),
            Err(err) => Err(format!("Folder picker error: {err}")),
        }
    })
}

fn find_existing_ancestor(path: &Path) -> Option<PathBuf> {
    let mut cur = Some(path);
    while let Some(p) = cur {
        if p.is_dir() {
            return Some(p.to_path_buf());
        }
        cur = p.parent();
    }
    None
}

pub fn perform_install(opts: &InstallOptions) -> Result<InstallResult, String> {
    perform_install_with_progress(opts, 0, |_| {})
}

pub fn perform_install_with_progress<F>(
    opts: &InstallOptions,
    parent_hwnd: isize,
    mut on_progress: F,
) -> Result<InstallResult, String>
where
    F: FnMut(InstallProgress),
{
    let mut emit = |percent: u8, stage: &str, detail: &str| {
        on_progress(InstallProgress {
            percent,
            stage: stage.to_string(),
            detail: detail.to_string(),
        });
    };

    emit(5, "Preparing installation", "Validating destination path");
    let target_dir = resolve_install_dir(&opts.install_dir, false)?;
    let target_dir_str = normalize_windows_path(&target_dir.to_string_lossy());

    emit(12, "Preparing installation", "Stopping running Glasspad instances");
    stop_running_glasspad();

    fs::create_dir_all(&target_dir)
        .map_err(|e| friendly_fs_error("create destination folder", &target_dir, &e))?;

    let mut installed_files = Vec::new();
    let mut warnings = Vec::new();

    let want_desktop = matches!(opts.mode, InstallMode::Full | InstallMode::DesktopOnly);
    let want_cli = matches!(opts.mode, InstallMode::Full | InstallMode::CliOnly);

    if want_desktop {
        emit(28, "Installing Desktop app", "Writing glasspad-desktop.exe");
        let bytes = load_payload("glasspad-desktop.exe", embedded::EMBEDDED_DESKTOP)
            .ok_or_else(|| "Desktop executable payload is missing in this build.".to_string())?;
        let dest = target_dir.join("glasspad-desktop.exe");
        fs::write(&dest, &bytes)
            .map_err(|e| friendly_fs_error("write glasspad-desktop.exe", &dest, &e))?;
        installed_files.push(normalize_windows_path(&dest.to_string_lossy()));
    }

    if want_cli {
        emit(50, "Installing CLI tool", "Writing glasspad.exe");
        let bytes = load_payload("glasspad.exe", embedded::EMBEDDED_CLI)
            .ok_or_else(|| "CLI executable payload is missing in this build.".to_string())?;
        let dest = target_dir.join("glasspad.exe");
        fs::write(&dest, &bytes)
            .map_err(|e| friendly_fs_error("write glasspad.exe", &dest, &e))?;
        installed_files.push(normalize_windows_path(&dest.to_string_lossy()));
    }

    emit(64, "Registering application", "Creating uninstaller");
    let uninstaller_dest = target_dir.join("uninstall-glasspad.exe");
    if let Ok(self_exe) = env::current_exe() {
        let self_norm = normalize_windows_path(&self_exe.to_string_lossy());
        let dest_norm = normalize_windows_path(&uninstaller_dest.to_string_lossy());
        if !self_norm.eq_ignore_ascii_case(&dest_norm) {
            if let Err(e) = fs::copy(&self_exe, &uninstaller_dest) {
                warnings.push(format!("Uninstaller copy skipped ({e})."));
            } else {
                installed_files.push(dest_norm);
            }
        }
    }

    if let Err(e) = register_uninstall_entry(&target_dir, &uninstaller_dest, want_desktop) {
        warnings.push(sanitize_warning_message(&format!(
            "App registration skipped: {e}"
        )));
    }

    let mut path_updated = false;
    if want_cli && opts.add_to_path {
        emit(74, "Configuring environment", "Adding CLI to User PATH");
        match add_dir_to_user_path(&target_dir) {
            Ok(()) => path_updated = true,
            Err(e) => warnings.push(sanitize_warning_message(&format!(
                "Could not update User PATH: {e}"
            ))),
        }
    }

    let mut start_menu_shortcut = false;
    let mut desktop_shortcut = false;
    if want_desktop && opts.create_shortcuts {
        emit(82, "Creating shortcuts", "Refreshing Start Menu and Desktop links");
        let desktop_exe = target_dir.join("glasspad-desktop.exe");
        match create_and_verify_shortcuts(&desktop_exe, opts.create_desktop_shortcut) {
            Ok((sm_ok, dt_ok)) => {
                start_menu_shortcut = sm_ok;
                desktop_shortcut = dt_ok;
            }
            Err(e) => {
                warnings.push(sanitize_warning_message(&format!(
                    "Shortcuts skipped: {e}"
                )));
            }
        }
    }

    let firewall_status = if opts.add_firewall_rule {
        emit(90, "Configuring firewall", "Allowing ports 5555–5556");
        match configure_firewall_rules(parent_hwnd) {
            FirewallOutcome::AlreadyActive => "Active".to_string(),
            FirewallOutcome::Configured => "Allowed".to_string(),
            FirewallOutcome::Skipped(msg) => {
                warnings.push(sanitize_warning_message(&msg));
                "Skipped".to_string()
            }
        }
    } else {
        "Skipped".to_string()
    };

    if opts.install_vigem_if_missing && VigemBackend::probe_driver().is_err() {
        emit(95, "Checking driver", "Installing ViGEmBus driver");
        if let Err(e) = download_and_run_vigem() {
            warnings.push(sanitize_warning_message(&format!(
                "ViGEmBus setup skipped: {e}"
            )));
        }
    }

    emit(100, "Complete", "Glasspad is ready");

    Ok(InstallResult {
        install_dir: target_dir_str,
        installed_files,
        warnings,
        has_desktop: want_desktop,
        has_cli: want_cli,
        start_menu_shortcut,
        desktop_shortcut,
        path_updated,
        firewall_status,
    })
}

pub fn perform_uninstall(custom_dir: Option<&str>) -> Result<String, String> {
    let target_dir = custom_dir
        .and_then(|s| resolve_install_dir(s, true).ok())
        .or_else(detect_existing_install_dir)
        .unwrap_or_else(default_install_dir);

    stop_running_glasspad();

    let _ = remove_stale_shortcuts();
    let _ = remove_dir_from_user_path(&target_dir);
    let _ = remove_uninstall_entry();

    for bin in ["glasspad-desktop.exe", "glasspad.exe"] {
        let p = target_dir.join(bin);
        if p.exists() {
            let _ = fs::remove_file(&p);
        }
    }

    let uninstaller = target_dir.join("uninstall-glasspad.exe");
    let _ = hidden_command("cmd")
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

    Ok(normalize_windows_path(&target_dir.to_string_lossy()))
}

pub fn launch_installed_desktop(install_dir: &str) -> Result<(), String> {
    let dir = resolve_install_dir(install_dir, false)?;
    let exe = dir.join("glasspad-desktop.exe");
    if !exe.exists() {
        return Err(format!("Desktop binary not found at {}", exe.display()));
    }
    Command::new(&exe)
        .current_dir(&dir)
        .spawn()
        .map_err(|e| format!("Failed to launch Glasspad: {e}"))?;
    Ok(())
}

fn friendly_fs_error(action: &str, path: &Path, err: &io::Error) -> String {
    if err.kind() == io::ErrorKind::PermissionDenied {
        return format!(
            "Permission denied trying to {action} at `{}`. Choose a writable folder (e.g. D:\\apps\\glasspad) or run as Administrator.",
            normalize_windows_path(&path.to_string_lossy())
        );
    }
    format!(
        "Failed to {action} at `{}`: {err}",
        normalize_windows_path(&path.to_string_lossy())
    )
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

fn hidden_command(program: &str) -> Command {
    let mut cmd = Command::new(program);
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd
}

fn stop_running_glasspad() {
    let mut killed_any = false;
    for image in ["glasspad-desktop.exe", "glasspad.exe"] {
        if let Ok(out) = hidden_command("taskkill")
            .args(["/F", "/IM", image])
            .output()
        {
            if out.status.success() {
                killed_any = true;
            }
        }
    }
    if killed_any {
        thread::sleep(Duration::from_millis(180));
    }
}

fn ps_escape(s: &str) -> String {
    s.replace('\'', "''")
}

fn run_powershell(script: &str) -> Result<(), String> {
    let out = hidden_command("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .output()
        .map_err(|e| format!("PowerShell launch failed: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        let cleaned = sanitize_warning_message(&err);
        return Err(if cleaned.is_empty() {
            "Command returned non-zero exit status.".to_string()
        } else {
            cleaned
        });
    }
    Ok(())
}

/// Strips raw PowerShell stack frames (`At line:`, `+ CategoryInfo`, `+ FullyQualifiedErrorId`)
/// and multi-line noise so warnings in UI are always a clean, concise single-line notice.
pub fn sanitize_warning_message(raw: &str) -> String {
    let mut kept = Vec::new();
    for line in raw.lines() {
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        if t.starts_with("At line:")
            || t.starts_with("+ CategoryInfo")
            || t.starts_with("+ FullyQualifiedErrorId")
            || t.starts_with("+ ~")
            || t.starts_with("+ ")
        {
            break;
        }
        kept.push(t);
        if kept.len() >= 2 {
            break;
        }
    }
    let joined = kept.join(" ");
    let compact: String = joined.split_whitespace().collect::<Vec<_>>().join(" ");
    if compact.len() > 140 {
        format!("{}…", &compact[..139].trim_end())
    } else {
        compact
    }
}

fn add_dir_to_user_path(dir: &Path) -> Result<(), String> {
    let dir_str = normalize_windows_path(&dir.to_string_lossy());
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
    let dir_str = normalize_windows_path(&dir.to_string_lossy());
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

fn known_folder_path(folder_id: &GUID) -> Option<PathBuf> {
    unsafe {
        if let Ok(pwstr) = SHGetKnownFolderPath(folder_id, KF_FLAG_DEFAULT, None) {
            let s = pwstr.to_string().ok();
            CoTaskMemFree(Some(pwstr.0 as *const c_void));
            if let Some(raw) = s {
                let norm = normalize_windows_path(&raw);
                if !norm.is_empty() {
                    return Some(PathBuf::from(norm));
                }
            }
        }
    }
    None
}

fn start_menu_programs_dir() -> Option<PathBuf> {
    known_folder_path(&FOLDERID_Programs).or_else(|| {
        env::var_os("APPDATA").map(|p| {
            PathBuf::from(p)
                .join("Microsoft")
                .join("Windows")
                .join("Start Menu")
                .join("Programs")
        })
    })
}

fn desktop_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(d) = known_folder_path(&FOLDERID_Desktop) {
        dirs.push(d);
    }
    if let Some(profile) = env::var_os("USERPROFILE") {
        let local_dt = PathBuf::from(normalize_windows_path(
            &PathBuf::from(profile).join("Desktop").to_string_lossy(),
        ));
        if !dirs
            .iter()
            .any(|p| p.to_string_lossy().eq_ignore_ascii_case(&local_dt.to_string_lossy()))
        {
            dirs.push(local_dt);
        }
    }
    dirs
}

fn notify_shell_dir_updated(dir: &Path) {
    let wide = to_wide(&normalize_windows_path(&dir.to_string_lossy()));
    unsafe {
        SHChangeNotify(
            SHCNE_UPDATEDIR,
            SHCNF_PATHW,
            Some(wide.as_ptr() as *const c_void),
            None,
        );
    }
}

pub fn remove_stale_shortcuts() -> Result<(), String> {
    if let Some(programs) = start_menu_programs_dir() {
        let legacy_folder = programs.join("Glasspad");
        if legacy_folder.exists() {
            let _ = fs::remove_dir_all(&legacy_folder);
        }
        let top_lnk = programs.join("Glasspad.lnk");
        if top_lnk.exists() {
            let _ = fs::remove_file(&top_lnk);
        }
        notify_shell_dir_updated(&programs);
    }

    for dt in desktop_dirs() {
        let lnk = dt.join("Glasspad.lnk");
        if lnk.exists() {
            let _ = fs::remove_file(&lnk);
            notify_shell_dir_updated(&dt);
        }
    }
    Ok(())
}

fn create_and_verify_shortcuts(
    desktop_exe: &Path,
    include_desktop: bool,
) -> Result<(bool, bool), String> {
    let norm_exe = PathBuf::from(normalize_windows_path(&desktop_exe.to_string_lossy()));
    if !norm_exe.is_file() {
        return Err(format!(
            "Target executable does not exist at `{}`",
            norm_exe.display()
        ));
    }
    let work_dir = norm_exe
        .parent()
        .ok_or_else(|| "Invalid executable parent folder".to_string())?
        .to_path_buf();

    let _ = remove_stale_shortcuts();

    let mut start_menu_ok = false;
    if let Some(programs) = start_menu_programs_dir() {
        fs::create_dir_all(&programs)
            .map_err(|e| format!("Failed creating Start Menu folder: {e}"))?;
        let sm_lnk = programs.join("Glasspad.lnk");
        create_and_verify_lnk(&sm_lnk, &norm_exe, &work_dir)?;
        notify_shell_dir_updated(&programs);
        start_menu_ok = true;
    }

    let mut desktop_ok = false;
    if include_desktop {
        if let Some(dt) = desktop_dirs().into_iter().next() {
            fs::create_dir_all(&dt)
                .map_err(|e| format!("Failed creating Desktop folder: {e}"))?;
            let dt_lnk = dt.join("Glasspad.lnk");
            create_and_verify_lnk(&dt_lnk, &norm_exe, &work_dir)?;
            notify_shell_dir_updated(&dt);
            desktop_ok = true;
        }
    }

    Ok((start_menu_ok, desktop_ok))
}

pub fn create_and_verify_lnk(
    lnk_path: &Path,
    target_exe: &Path,
    work_dir: &Path,
) -> Result<(), String> {
    let lnk_str = normalize_windows_path(&lnk_path.to_string_lossy());
    let target_norm = normalize_windows_path(&target_exe.to_string_lossy());
    let work_norm = normalize_windows_path(&work_dir.to_string_lossy());

    if !Path::new(&target_norm).is_file() {
        return Err(format!("Shortcut target `{target_norm}` does not exist"));
    }

    let target_str = expand_long_windows_path(&target_norm);
    let work_str = expand_long_windows_path(&work_norm);

    with_sta_com(move || unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)
            .map_err(|e| format!("IShellLinkW init failed: {e}"))?;

        let target_w = to_wide(&target_str);
        let work_w = to_wide(&work_str);
        let lnk_w = to_wide(&lnk_str);

        link.SetPath(PCWSTR(target_w.as_ptr()))
            .map_err(|e| format!("SetPath failed: {e}"))?;
        link.SetWorkingDirectory(PCWSTR(work_w.as_ptr()))
            .map_err(|e| format!("SetWorkingDirectory failed: {e}"))?;
        link.SetIconLocation(PCWSTR(target_w.as_ptr()), 0)
            .map_err(|e| format!("SetIconLocation failed: {e}"))?;
        link.SetDescription(w!("Glasspad Virtual Controller"))
            .map_err(|e| format!("SetDescription failed: {e}"))?;

        let persist: IPersistFile = link
            .cast()
            .map_err(|e| format!("IPersistFile cast failed: {e}"))?;
        persist
            .Save(PCWSTR(lnk_w.as_ptr()), true)
            .map_err(|e| format!("Saving shortcut `{lnk_str}` failed: {e}"))?;

        verify_lnk_file(&lnk_w, &target_str)
    })
}

unsafe fn verify_lnk_file(lnk_w: &[u16], expected_target: &str) -> Result<(), String> {
    let check_link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)
        .map_err(|e| format!("Shortcut verification init failed: {e}"))?;
    let check_persist: IPersistFile = check_link
        .cast()
        .map_err(|e| format!("Shortcut verification cast failed: {e}"))?;
    check_persist
        .Load(PCWSTR(lnk_w.as_ptr()), STGM_READ)
        .map_err(|e| format!("Shortcut verification load failed: {e}"))?;

    let mut path_buf = [0u16; 1024];
    let mut find_data = WIN32_FIND_DATAW::default();
    check_link
        .GetPath(&mut path_buf, &mut find_data, SLGP_RAWPATH.0 as u32)
        .map_err(|e| format!("Shortcut target read failed: {e}"))?;

    let actual_target = normalize_windows_path(&utf16_z_to_string(&path_buf));
    if !actual_target.eq_ignore_ascii_case(expected_target) || !Path::new(&actual_target).is_file()
    {
        return Err(format!(
            "Shortcut target verification failed: `{actual_target}`"
        ));
    }

    let mut icon_buf = [0u16; 1024];
    let mut icon_idx: i32 = -1;
    check_link
        .GetIconLocation(&mut icon_buf, &mut icon_idx)
        .map_err(|e| format!("Shortcut icon read failed: {e}"))?;
    let actual_icon = normalize_windows_path(&utf16_z_to_string(&icon_buf));
    if !actual_icon.eq_ignore_ascii_case(expected_target) || icon_idx != 0 {
        return Err(format!(
            "Shortcut icon verification failed: `{actual_icon},{icon_idx}`"
        ));
    }

    Ok(())
}

fn register_uninstall_entry(
    install_dir: &Path,
    uninstaller_exe: &Path,
    has_desktop: bool,
) -> Result<(), String> {
    let norm_dir = normalize_windows_path(&install_dir.to_string_lossy());
    let norm_uninstaller = normalize_windows_path(&uninstaller_exe.to_string_lossy());
    let icon_path = if has_desktop {
        normalize_windows_path(&install_dir.join("glasspad-desktop.exe").to_string_lossy())
    } else {
        norm_uninstaller.clone()
    };
    let uninstall_cmd = format!("\"{norm_uninstaller}\" --uninstall");

    let pairs = [
        ("DisplayName", "Glasspad"),
        ("DisplayVersion", APP_VERSION),
        ("Publisher", "zzz-nayan"),
        ("InstallLocation", &norm_dir),
        ("DisplayIcon", &icon_path),
        ("UninstallString", &uninstall_cmd),
    ];

    for (name, val) in pairs {
        let out = hidden_command("reg")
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
            return Err(format!("Registry update for `{name}` failed"));
        }
    }
    Ok(())
}

fn remove_uninstall_entry() -> Result<(), String> {
    let _ = hidden_command("reg")
        .args(["delete", UNINSTALL_REG_KEY, "/f"])
        .output();
    Ok(())
}

fn detect_existing_install_dir() -> Option<PathBuf> {
    let out = hidden_command("reg")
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
            let norm = normalize_windows_path(val);
            if !norm.is_empty() {
                return Some(PathBuf::from(norm));
            }
        }
    }
    None
}

pub fn firewall_rule_is_active(show_stdout: &str, required_ports: &[&str]) -> bool {
    let mut enabled_yes = false;
    let mut direction_in = false;
    let mut action_allow = false;
    let mut local_port_line = String::new();

    for line in show_stdout.lines() {
        let trimmed = line.trim();
        if let Some((k, v)) = trimmed.split_once(':') {
            let key = k.trim();
            let val = v.trim();
            if key.eq_ignore_ascii_case("Enabled") {
                enabled_yes = val.eq_ignore_ascii_case("Yes");
            } else if key.eq_ignore_ascii_case("Direction") {
                direction_in = val.eq_ignore_ascii_case("In");
            } else if key.eq_ignore_ascii_case("Action") {
                action_allow = val.eq_ignore_ascii_case("Allow");
            } else if key.eq_ignore_ascii_case("LocalPort") {
                local_port_line = val.to_string();
            }
        }
    }

    if !(enabled_yes && direction_in && action_allow) {
        return false;
    }

    let ports: Vec<&str> = local_port_line
        .split(',')
        .map(|p| p.trim())
        .filter(|p| !p.is_empty())
        .collect();
    required_ports.iter().all(|req| ports.contains(req))
}

fn check_firewall_rule(name: &str, required_ports: &[&str]) -> bool {
    let arg_name = format!("name={name}");
    let Ok(out) = hidden_command("netsh")
        .args(["advfirewall", "firewall", "show", "rule", &arg_name])
        .output()
    else {
        return false;
    };
    if !out.status.success() {
        return false;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    firewall_rule_is_active(&text, required_ports)
}

fn firewall_rules_already_configured() -> bool {
    check_firewall_rule(FIREWALL_RULE_UDP, &["5555", "5556"])
        && check_firewall_rule(FIREWALL_RULE_TCP, &["5555"])
}

fn is_process_elevated() -> bool {
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return false;
        }
        let mut elevation = TOKEN_ELEVATION::default();
        let mut returned_len = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            Some(&mut elevation as *mut _ as *mut c_void),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut returned_len,
        )
        .is_ok();
        let _ = CloseHandle(token);
        ok && elevation.TokenIsElevated != 0
    }
}

pub fn apply_firewall_rules_elevated() -> Result<(), String> {
    for legacy_or_existing in [FIREWALL_RULE_LEGACY, FIREWALL_RULE_UDP, FIREWALL_RULE_TCP] {
        let arg_name = format!("name={legacy_or_existing}");
        let _ = hidden_command("netsh")
            .args(["advfirewall", "firewall", "delete", "rule", &arg_name])
            .output();
    }

    let rules = [
        (FIREWALL_RULE_UDP, "UDP", "5555,5556"),
        (FIREWALL_RULE_TCP, "TCP", "5555"),
    ];

    for (name, proto, ports) in rules {
        let out = hidden_command("netsh")
            .args([
                "advfirewall",
                "firewall",
                "add",
                "rule",
                &format!("name={name}"),
                "dir=in",
                "action=allow",
                &format!("protocol={proto}"),
                &format!("localport={ports}"),
                "profile=any",
            ])
            .output()
            .map_err(|e| format!("Failed executing netsh: {e}"))?;
        if !out.status.success() {
            return Err(format!("Failed adding {proto} firewall rule."));
        }
    }

    Ok(())
}

fn configure_firewall_rules(parent_hwnd: isize) -> FirewallOutcome {
    if firewall_rules_already_configured() {
        return FirewallOutcome::AlreadyActive;
    }

    if is_process_elevated() {
        return match apply_firewall_rules_elevated() {
            Ok(()) => FirewallOutcome::Configured,
            Err(_) => FirewallOutcome::Skipped(
                "Firewall rule skipped (Windows Firewall update failed).".to_string(),
            ),
        };
    }

    let Ok(self_exe) = env::current_exe() else {
        return FirewallOutcome::Skipped(
            "Firewall rule skipped (setup executable path unavailable).".to_string(),
        );
    };

    let exe_norm = normalize_windows_path(&self_exe.to_string_lossy());
    let exe_w = to_wide(&exe_norm);
    let params_w = to_wide("--apply-firewall");

    unsafe {
        let mut sei = SHELLEXECUTEINFOW {
            cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOCLOSEPROCESS,
            hwnd: HWND(parent_hwnd as *mut c_void),
            lpVerb: w!("runas"),
            lpFile: PCWSTR(exe_w.as_ptr()),
            lpParameters: PCWSTR(params_w.as_ptr()),
            nShow: SW_HIDE.0,
            ..Default::default()
        };

        if let Err(err) = ShellExecuteExW(&mut sei) {
            if err.code() == HRESULT::from_win32(ERROR_CANCELLED.0) {
                return FirewallOutcome::Skipped(
                    "Firewall rule skipped (administrator permission declined).".to_string(),
                );
            }
            return FirewallOutcome::Skipped(
                "Firewall rule skipped (could not request administrator permission).".to_string(),
            );
        }

        if sei.hProcess.is_invalid() {
            return FirewallOutcome::Skipped(
                "Firewall rule skipped (elevation process unavailable).".to_string(),
            );
        }

        let _ = WaitForSingleObject(sei.hProcess, 120_000);
        let mut exit_code: u32 = 1;
        let _ = GetExitCodeProcess(sei.hProcess, &mut exit_code);
        let _ = CloseHandle(sei.hProcess);

        if exit_code == 0 {
            FirewallOutcome::Configured
        } else {
            FirewallOutcome::Skipped(
                "Firewall rule skipped (Windows Firewall update failed).".to_string(),
            )
        }
    }
}

fn download_and_run_vigem() -> Result<(), String> {
    let script = format!(
        "$tmp = Join-Path $env:TEMP 'ViGEmBus_Setup.exe'; \
         Invoke-WebRequest -Uri '{url}' -OutFile $tmp -UseBasicParsing; \
         $p = Start-Process $tmp -ArgumentList '/passive' -Wait -PassThru; \
         Remove-Item -Force $tmp -ErrorAction SilentlyContinue; \
         if ($p.ExitCode -ne 0) {{ throw ('ViGEmBus installer exited with code ' + $p.ExitCode) }}",
        url = VIGEM_RELEASE_URL
    );
    run_powershell(&script)
}

struct ComApartmentGuard;
impl Drop for ComApartmentGuard {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

fn with_sta_com<F, R>(f: F) -> Result<R, String>
where
    F: FnOnce() -> Result<R, String> + Send + 'static,
    R: Send + 'static,
{
    let handle = thread::spawn(move || unsafe {
        let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        if hr.is_err() {
            return Err(format!("COM initialization failed: {hr:?}"));
        }
        let _guard = ComApartmentGuard;
        f()
    });
    handle
        .join()
        .map_err(|_| "Background Windows UI thread panicked.".to_string())?
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn expand_long_windows_path(path: &str) -> String {
    let wide = to_wide(path);
    unsafe {
        let needed = GetLongPathNameW(PCWSTR(wide.as_ptr()), None);
        if needed > 0 {
            let mut buf = vec![0u16; needed as usize];
            let len = GetLongPathNameW(PCWSTR(wide.as_ptr()), Some(&mut buf));
            if len > 0 && (len as usize) < buf.len() {
                let s = String::from_utf16_lossy(&buf[..len as usize]);
                let norm = normalize_windows_path(&s);
                if !norm.is_empty() {
                    return norm;
                }
            }
        }
    }
    normalize_windows_path(path)
}

fn utf16_z_to_string(buf: &[u16]) -> String {
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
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
    fn normalizes_drive_relative_and_slashes() {
        assert_eq!(normalize_windows_path("D:apps/glasspad"), r"D:\apps\glasspad");
        assert_eq!(normalize_windows_path("d:apps/glasspad/"), r"D:\apps\glasspad");
        assert_eq!(normalize_windows_path("d:"), r"D:\");
        assert_eq!(
            normalize_windows_path(r#"  "C:/Users/Test//Glasspad/"  "#),
            r"C:\Users\Test\Glasspad"
        );
    }

    #[test]
    fn strips_extended_unc_prefixes() {
        assert_eq!(
            normalize_windows_path(r"\\?\D:\apps\glasspad\"),
            r"D:\apps\glasspad"
        );
        assert_eq!(
            normalize_windows_path(r"\\?\UNC\fileserver\share\glasspad\"),
            r"\\fileserver\share\glasspad"
        );
    }

    #[test]
    fn resolves_dot_segments_cleanly() {
        assert_eq!(
            normalize_windows_path(r"D:\apps\foo\..\glasspad\.\bin\.."),
            r"D:\apps\glasspad"
        );
        assert_eq!(
            normalize_windows_path(r"D:\apps\..\..\glasspad"),
            r"D:\glasspad"
        );
    }

    #[test]
    fn resolve_install_dir_rejects_unrooted_for_ui() {
        assert!(resolve_install_dir("apps/glasspad", false).is_err());
        assert_eq!(
            resolve_install_dir("D:apps/glasspad", false).unwrap(),
            PathBuf::from(r"D:\apps\glasspad")
        );
    }

    #[test]
    fn sanitize_warning_strips_powershell_stack_trace() {
        let raw = "Firewall rule setup failed\nAt line:1 char:438\n+ ... Hidden; if ($p.ExitCode -ne 0) { throw 'Firewall rule setup failed' }\n    + CategoryInfo          : OperationStopped: (Firewall rule setup failed:String) [], RuntimeException\n    + FullyQualifiedErrorId : Firewall rule setup failed";
        assert_eq!(sanitize_warning_message(raw), "Firewall rule setup failed");
    }

    #[test]
    fn firewall_rule_parser_detects_active_ports() {
        let sample = "\nRule Name:                            Glasspad Controller (UDP)\n----------------------------------------------------------------------\nEnabled:                              Yes\nDirection:                            In\nProfiles:                             Domain,Private,Public\nProtocol:                             UDP\nLocalPort:                            5555,5556\nAction:                               Allow\nOk.\n";
        assert!(firewall_rule_is_active(sample, &["5555", "5556"]));
        assert!(!firewall_rule_is_active(sample, &["5555", "5557"]));

        let disabled = sample.replace("Yes", "No");
        assert!(!firewall_rule_is_active(&disabled, &["5555", "5556"]));
    }

    #[test]
    fn create_and_verify_real_shortcut() {
        let temp_root = env::temp_dir().join(format!("glasspad_lnk_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&temp_root);
        fs::create_dir_all(&temp_root).unwrap();

        let fake_exe = temp_root.join("glasspad-desktop.exe");
        fs::write(&fake_exe, b"MZ").unwrap();
        let lnk_path = temp_root.join("Glasspad.lnk");

        create_and_verify_lnk(&lnk_path, &fake_exe, &temp_root)
            .expect("shortcut creation and verification should succeed");
        assert!(lnk_path.exists());

        let _ = fs::remove_dir_all(&temp_root);
    }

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
    fn install_options_serde_defaults_shortcut_flags() {
        let json = r#"{
            "mode": "full",
            "install_dir": "D:apps/glasspad",
            "add_to_path": true,
            "add_firewall_rule": true,
            "install_vigem_if_missing": false
        }"#;
        let opts: InstallOptions = serde_json::from_str(json).expect("deserialize InstallOptions");
        assert_eq!(opts.mode, InstallMode::Full);
        assert!(opts.create_shortcuts);
        assert!(opts.create_desktop_shortcut);
    }
}
