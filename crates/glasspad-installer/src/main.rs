#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod installer;

use std::env;

use installer::{
    apply_firewall_rules_elevated, default_install_dir, launch_installed_desktop,
    normalize_windows_path, perform_install, perform_install_with_progress, perform_uninstall,
    pick_install_folder, probe_environment, resolve_install_dir, InstallMode, InstallOptions,
    InstallResult, InstallerProbe,
};
use tauri::{Emitter, LogicalSize};

fn window_hwnd(window: &tauri::WebviewWindow) -> isize {
    window.hwnd().map(|h| h.0 as isize).unwrap_or(0)
}

#[tauri::command]
fn get_probe(uninstall: tauri::State<'_, bool>) -> InstallerProbe {
    probe_environment(*uninstall)
}

#[tauri::command]
fn normalize_install_path(path: String) -> String {
    normalize_windows_path(&path)
}

#[tauri::command]
async fn browse_install_dir(
    window: tauri::WebviewWindow,
    current_dir: Option<String>,
) -> Result<Option<String>, String> {
    let parent_hwnd = window_hwnd(&window);
    tauri::async_runtime::spawn_blocking(move || {
        pick_install_folder(parent_hwnd, current_dir.as_deref())
    })
    .await
    .map_err(|e| format!("Folder picker failed: {e}"))?
}

#[tauri::command]
async fn run_install(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    options: InstallOptions,
) -> Result<InstallResult, String> {
    let parent_hwnd = window_hwnd(&window);
    tauri::async_runtime::spawn_blocking(move || {
        perform_install_with_progress(&options, parent_hwnd, |progress| {
            let _ = app.emit("install-progress", progress);
        })
    })
    .await
    .map_err(|e| format!("Installer task failed: {e}"))?
}

#[tauri::command]
async fn run_uninstall(install_dir: Option<String>) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || perform_uninstall(install_dir.as_deref()))
        .await
        .map_err(|e| format!("Uninstaller task failed: {e}"))?
}

#[tauri::command]
fn launch_app(install_dir: String) -> Result<(), String> {
    launch_installed_desktop(&install_dir)
}

#[tauri::command]
fn set_window_size(window: tauri::WebviewWindow, width: f64, height: f64) -> Result<(), String> {
    window
        .set_size(LogicalSize::new(width, height))
        .map_err(|e| e.to_string())
}

struct CliAction {
    apply_firewall: bool,
    uninstall: bool,
    headless: bool,
    mode: InstallMode,
    dir: Option<String>,
    add_to_path: bool,
    create_shortcuts: bool,
    create_desktop_shortcut: bool,
}

fn parse_cli_args() -> CliAction {
    let exe_is_uninstaller = env::current_exe()
        .ok()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()))
        .map(|n| n.contains("uninstall"))
        .unwrap_or(false);

    let mut action = CliAction {
        apply_firewall: false,
        uninstall: exe_is_uninstaller,
        headless: false,
        mode: InstallMode::Full,
        dir: None,
        add_to_path: true,
        create_shortcuts: true,
        create_desktop_shortcut: true,
    };

    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--apply-firewall" => {
                action.apply_firewall = true;
            }
            "--cli-only" => {
                action.headless = true;
                action.mode = InstallMode::CliOnly;
                action.create_shortcuts = false;
                action.create_desktop_shortcut = false;
            }
            "--desktop-only" => {
                action.headless = true;
                action.mode = InstallMode::DesktopOnly;
            }
            "--full" => {
                action.headless = true;
                action.mode = InstallMode::Full;
            }
            "--quiet" => {
                action.headless = true;
            }
            "--uninstall" => {
                action.uninstall = true;
            }
            "--no-path" => {
                action.add_to_path = false;
            }
            "--no-shortcuts" => {
                action.create_shortcuts = false;
                action.create_desktop_shortcut = false;
            }
            "--no-desktop-shortcut" => {
                action.create_desktop_shortcut = false;
            }
            "--dir" => {
                action.dir = args.next();
            }
            "--help" | "-h" => {
                println!(
                    "Glasspad Setup\n\n\
                     Flags:\n  \
                       --full                 Install Desktop + CLI silently\n  \
                       --cli-only             Install only `glasspad` CLI silently\n  \
                       --desktop-only         Install only Desktop app silently\n  \
                       --dir <PATH>           Custom install directory\n  \
                       --no-path              Skip updating User PATH\n  \
                       --no-shortcuts         Skip Start Menu / Desktop shortcuts\n  \
                       --no-desktop-shortcut  Create Start Menu shortcut only\n  \
                       --uninstall            Uninstall Glasspad (combine with --quiet for silent)"
                );
                std::process::exit(0);
            }
            _ => {}
        }
    }

    action
}

fn main() {
    let action = parse_cli_args();

    if action.apply_firewall {
        match apply_firewall_rules_elevated() {
            Ok(()) => std::process::exit(0),
            Err(err) => {
                eprintln!("{err}");
                std::process::exit(1);
            }
        }
    }

    if action.headless {
        if action.uninstall {
            match perform_uninstall(action.dir.as_deref()) {
                Ok(msg) => {
                    println!("Uninstalled Glasspad from {msg}");
                    std::process::exit(0);
                }
                Err(err) => {
                    eprintln!("Uninstall failed: {err}");
                    std::process::exit(1);
                }
            }
        } else {
            let dir = match action.dir {
                Some(raw) => match resolve_install_dir(&raw, true) {
                    Ok(p) => p.to_string_lossy().into_owned(),
                    Err(err) => {
                        eprintln!("Invalid install directory: {err}");
                        std::process::exit(1);
                    }
                },
                None => default_install_dir().to_string_lossy().into_owned(),
            };
            let opts = InstallOptions {
                mode: action.mode,
                install_dir: dir,
                add_to_path: action.add_to_path,
                create_shortcuts: action.create_shortcuts,
                create_desktop_shortcut: action.create_desktop_shortcut,
                add_firewall_rule: false,
                install_vigem_if_missing: false,
            };
            match perform_install(&opts) {
                Ok(res) => {
                    println!("Installed Glasspad to {}", res.install_dir);
                    for f in &res.installed_files {
                        println!("  + {f}");
                    }
                    for w in &res.warnings {
                        eprintln!("  ! {w}");
                    }
                    std::process::exit(0);
                }
                Err(err) => {
                    eprintln!("Install failed: {err}");
                    std::process::exit(1);
                }
            }
        }
    }

    let start_uninstall = action.uninstall;

    tauri::Builder::default()
        .manage(start_uninstall)
        .invoke_handler(tauri::generate_handler![
            get_probe,
            normalize_install_path,
            browse_install_dir,
            run_install,
            run_uninstall,
            launch_app,
            set_window_size
        ])
        .run(tauri::generate_context!())
        .expect("error while running Glasspad Setup");
}
