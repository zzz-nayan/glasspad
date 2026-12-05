#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod installer;

use std::env;

use installer::{
    default_install_dir, launch_installed_desktop, perform_install, perform_uninstall,
    probe_environment, InstallMode, InstallOptions, InstallResult, InstallerProbe,
};

#[tauri::command]
fn get_probe(uninstall: tauri::State<'_, bool>) -> InstallerProbe {
    probe_environment(*uninstall)
}

#[tauri::command]
fn run_install(options: InstallOptions) -> Result<InstallResult, String> {
    perform_install(&options)
}

#[tauri::command]
fn run_uninstall(install_dir: Option<String>) -> Result<String, String> {
    perform_uninstall(install_dir.as_deref())
}

#[tauri::command]
fn launch_app(install_dir: String) -> Result<(), String> {
    launch_installed_desktop(&install_dir)
}

struct CliAction {
    uninstall: bool,
    headless: bool,
    mode: InstallMode,
    dir: Option<String>,
    add_to_path: bool,
    create_shortcuts: bool,
}

fn parse_cli_args() -> CliAction {
    let exe_is_uninstaller = env::current_exe()
        .ok()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()))
        .map(|n| n.contains("uninstall"))
        .unwrap_or(false);

    let mut action = CliAction {
        uninstall: exe_is_uninstaller,
        headless: false,
        mode: InstallMode::Full,
        dir: None,
        add_to_path: true,
        create_shortcuts: true,
    };

    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--cli-only" => {
                action.headless = true;
                action.mode = InstallMode::CliOnly;
                action.create_shortcuts = false;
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
            }
            "--dir" => {
                action.dir = args.next();
            }
            "--help" | "-h" => {
                println!(
                    "Glasspad Setup\n\n\
                     Flags:\n  \
                       --full            Install Desktop + CLI silently\n  \
                       --cli-only        Install only `glasspad` CLI silently\n  \
                       --desktop-only    Install only Desktop app silently\n  \
                       --dir <PATH>      Custom install directory\n  \
                       --no-path         Skip updating User PATH\n  \
                       --no-shortcuts    Skip Start Menu / Desktop shortcuts\n  \
                       --uninstall       Uninstall Glasspad (combine with --quiet for silent)"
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

    if action.headless {
        if action.uninstall {
            match perform_uninstall(action.dir.as_deref()) {
                Ok(msg) => {
                    println!("{msg}");
                    std::process::exit(0);
                }
                Err(err) => {
                    eprintln!("Uninstall failed: {err}");
                    std::process::exit(1);
                }
            }
        } else {
            let dir = action
                .dir
                .unwrap_or_else(|| default_install_dir().to_string_lossy().into_owned());
            let opts = InstallOptions {
                mode: action.mode,
                install_dir: dir,
                add_to_path: action.add_to_path,
                create_shortcuts: action.create_shortcuts,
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
            run_install,
            run_uninstall,
            launch_app
        ])
        .run(tauri::generate_context!())
        .expect("error while running Glasspad Setup");
}
