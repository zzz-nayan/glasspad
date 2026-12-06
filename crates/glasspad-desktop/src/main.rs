#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod state;
mod tray;

use std::sync::Arc;
use tauri::{Manager, RunEvent, WindowEvent};

use state::DesktopState;

fn main() {
    let app_state = Arc::new(DesktopState::new());

    let app = tauri::Builder::default()
        .manage(Arc::clone(&app_state))
        .invoke_handler(tauri::generate_handler![
            commands::get_status,
            commands::set_force_xbox,
            commands::set_target_mode,
            commands::set_preset,
            commands::set_deadzone,
            commands::set_gyro_config,
            commands::set_paddle_bindings,
            commands::set_debug_overrides,
            commands::toggle_adb,
            commands::test_rumble,
            commands::set_security_mode,
            commands::rotate_pairing_code,
            commands::approve_device,
            commands::deny_device,
            commands::set_device_enabled,
            commands::set_device_duration,
            commands::revoke_device,
            commands::open_settings_window,
        ])
        .setup(|app| {
            tray::setup_tray(app)?;
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                let _ = window.hide();
                if window.label() == "main" {
                    if let Some(settings) = window.app_handle().get_webview_window("settings") {
                        let _ = settings.hide();
                    }
                }
                api.prevent_close();
            }
        })
        .build(tauri::generate_context!())
        .expect("error while building glasspad-desktop");

    app.run(move |app_handle, event| {
        if let RunEvent::Exit = event {
            let state = app_handle.state::<Arc<DesktopState>>();
            state.shutdown();
        }
    });
}
