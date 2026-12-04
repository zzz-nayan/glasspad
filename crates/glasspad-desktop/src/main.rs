#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use glasspad_core::{
    detect_lan_ipv4, ControllerMode, GamepadState, NetConfig, NetHandle, ProfileMapping,
    RumblePacket, VigemController,
};
use serde::Serialize;
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    Emitter, Manager, State, WindowEvent,
};

#[derive(Debug, Clone, Serialize)]
struct StatusPayload {
    lan_ip: String,
    port: u16,
    mode: String,
    connected: bool,
    client_addr: Option<String>,
    vigem_ready: bool,
    state: GamepadState,
}

struct AppState {
    mode: Mutex<ControllerMode>,
    latest_state: Mutex<GamepadState>,
    client_addr: Mutex<Option<String>>,
    vigem_ready: Mutex<bool>,
}

#[tauri::command]
fn get_status(state: State<'_, Arc<AppState>>) -> StatusPayload {
    let lan_ip = detect_lan_ipv4()
        .map(|ip| ip.to_string())
        .unwrap_or_else(|| "127.0.0.1".to_string());
    let mode = state.mode.lock().map(|m| m.as_str().to_string()).unwrap_or_else(|_| "xbox".into());
    let client_addr = state.client_addr.lock().ok().and_then(|c| c.clone());
    let vigem_ready = state.vigem_ready.lock().map(|v| *v).unwrap_or(false);
    let gamepad = state.latest_state.lock().map(|s| *s).unwrap_or_default();

    StatusPayload {
        lan_ip,
        port: 5555,
        mode,
        connected: client_addr.is_some(),
        client_addr,
        vigem_ready,
        state: gamepad,
    }
}

fn main() {
    let app_state = Arc::new(AppState {
        mode: Mutex::new(ControllerMode::Xbox360),
        latest_state: Mutex::new(GamepadState::default()),
        client_addr: Mutex::new(None),
        vigem_ready: Mutex::new(false),
    });

    let state_for_bg = Arc::clone(&app_state);

    tauri::Builder::default()
        .manage(app_state)
        .invoke_handler(tauri::generate_handler![get_status])
        .setup(move |app| {
            let show_item = MenuItem::with_id(app, "show", "Show Glasspad", true, None::<&str>)?;
            let quit_item = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show_item, &quit_item])?;

            let _tray = TrayIconBuilder::new()
                .menu(&menu)
                .tooltip("Glasspad Virtual Controller")
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "show" => {
                        if let Some(window) = app.get_webview_window("main") {
                            let _ = window.show();
                            let _ = window.set_focus();
                        }
                    }
                    "quit" => {
                        app.exit(0);
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        let app = tray.app_handle();
                        if let Some(window) = app.get_webview_window("main") {
                            let _ = window.show();
                            let _ = window.set_focus();
                        }
                    }
                })
                .build(app)?;

            let handle = app.handle().clone();
            thread::spawn(move || {
                let (rumble_tx, rumble_rx) = mpsc::channel::<RumblePacket>();
                let mut controller = VigemController::connect(ControllerMode::Xbox360, Some(rumble_tx)).ok();
                if let Ok(mut ready) = state_for_bg.vigem_ready.lock() {
                    *ready = controller.is_some();
                }

                let Ok((net, input_rx)) = NetHandle::start(NetConfig::default()) else {
                    return;
                };
                let profile = ProfileMapping::default();

                loop {
                    while let Ok(rumble) = rumble_rx.try_recv() {
                        net.send_rumble(rumble.large_motor, rumble.small_motor);
                    }

                    match input_rx.recv_timeout(Duration::from_millis(33)) {
                        Ok(received) => {
                            let gp = GamepadState::from_packet(received.packet, &profile);
                            if let Some(ctrl) = controller.as_mut() {
                                let _ = ctrl.update(&gp);
                            }
                            if let Ok(mut s) = state_for_bg.latest_state.lock() {
                                *s = gp;
                            }
                            if let Ok(mut c) = state_for_bg.client_addr.lock() {
                                *c = Some(received.client.addr.to_string());
                            }
                            let _ = handle.emit("gamepad-state", gp);
                        }
                        Err(mpsc::RecvTimeoutError::Timeout) => {}
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    }
                }
            });

            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                let _ = window.hide();
                api.prevent_close();
            }
        })
        .run(tauri::generate_context!())
        .expect("error while running glasspad-desktop");
}
