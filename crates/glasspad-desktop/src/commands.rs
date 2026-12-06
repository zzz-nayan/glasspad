use std::sync::Arc;
use tauri::{AppHandle, Manager, State, WebviewUrl, WebviewWindowBuilder};

use crate::state::{DebugOverrides, DesktopState, SettingsUpdate, StatusPayload};

#[tauri::command]
pub fn get_status(state: State<'_, Arc<DesktopState>>) -> StatusPayload {
    state.status()
}

#[tauri::command]
pub fn update_settings(
    state: State<'_, Arc<DesktopState>>,
    settings: SettingsUpdate,
) -> Result<StatusPayload, String> {
    state.update_settings(settings)
}

#[tauri::command]
pub fn set_port(state: State<'_, Arc<DesktopState>>, port: u16) -> Result<StatusPayload, String> {
    state.set_port(port)
}

#[tauri::command]
pub fn retry_engine(state: State<'_, Arc<DesktopState>>) -> Result<StatusPayload, String> {
    state.retry_engine()
}

#[tauri::command]
pub fn set_force_xbox(state: State<'_, Arc<DesktopState>>, force: bool) -> Result<StatusPayload, String> {
    state.set_force_xbox(force)
}

#[tauri::command]
pub fn set_target_mode(state: State<'_, Arc<DesktopState>>, mode: String) -> Result<StatusPayload, String> {
    state.set_target_mode(&mode)
}

#[tauri::command]
pub fn set_preset(state: State<'_, Arc<DesktopState>>, preset: String) -> Result<StatusPayload, String> {
    state.set_preset(&preset)
}

#[tauri::command]
pub fn set_deadzone(state: State<'_, Arc<DesktopState>>, deadzone: f32) -> Result<StatusPayload, String> {
    state.set_deadzone(deadzone)
}

#[tauri::command]
pub fn set_gyro_config(
    state: State<'_, Arc<DesktopState>>,
    mode: String,
    activation: String,
    sensitivity: f32,
    invert_x: bool,
    invert_y: bool,
) -> Result<StatusPayload, String> {
    state.set_gyro_config(&mode, &activation, sensitivity, invert_x, invert_y)
}

#[tauri::command]
pub fn set_paddle_bindings(
    state: State<'_, Arc<DesktopState>>,
    bindings: [String; 4],
) -> Result<StatusPayload, String> {
    state.set_paddle_bindings(bindings)
}

#[tauri::command]
pub fn set_debug_overrides(
    state: State<'_, Arc<DesktopState>>,
    overrides: DebugOverrides,
) -> Result<StatusPayload, String> {
    state.set_debug_overrides(overrides)
}

#[tauri::command]
pub fn toggle_adb(state: State<'_, Arc<DesktopState>>, enable: bool) -> Result<StatusPayload, String> {
    state.toggle_adb(enable)
}

#[tauri::command]
pub fn test_rumble(state: State<'_, Arc<DesktopState>>) -> Result<(), String> {
    state.send_rumble_pulse()
}

#[tauri::command]
pub fn set_security_mode(state: State<'_, Arc<DesktopState>>, mode: String) -> Result<StatusPayload, String> {
    state.set_security_mode(&mode)
}

#[tauri::command]
pub fn rotate_pairing_code(state: State<'_, Arc<DesktopState>>) -> Result<StatusPayload, String> {
    state.rotate_pairing_code()
}

#[tauri::command]
pub fn approve_device(
    state: State<'_, Arc<DesktopState>>,
    pair_id: String,
    choice: String,
    custom_value: Option<u64>,
    custom_unit: Option<String>,
) -> Result<StatusPayload, String> {
    state.approve_device(&pair_id, &choice, custom_value, custom_unit)
}

#[tauri::command]
pub fn deny_device(state: State<'_, Arc<DesktopState>>, pair_id: String) -> Result<StatusPayload, String> {
    state.deny_device(&pair_id)
}

#[tauri::command]
pub fn set_device_enabled(
    state: State<'_, Arc<DesktopState>>,
    device_id: String,
    enabled: bool,
) -> Result<StatusPayload, String> {
    state.set_device_enabled(&device_id, enabled)
}

#[tauri::command]
pub fn set_device_duration(
    state: State<'_, Arc<DesktopState>>,
    device_id: String,
    choice: String,
    custom_value: Option<u64>,
    custom_unit: Option<String>,
) -> Result<StatusPayload, String> {
    state.set_device_duration(&device_id, &choice, custom_value, custom_unit)
}

#[tauri::command]
pub fn revoke_device(
    state: State<'_, Arc<DesktopState>>,
    device_id: String,
) -> Result<StatusPayload, String> {
    state.revoke_device(&device_id)
}

#[tauri::command]
pub async fn open_settings_window(app: AppHandle, tab: Option<String>) -> Result<(), String> {
    let tab_name = tab.unwrap_or_else(|| "security".to_string());
    if let Some(win) = app.get_webview_window("settings") {
        let _ = win.eval(&format!("window.switchSettingsTab?.({tab_name:?});"));
        let _ = win.unminimize();
        win.show().map_err(|e| e.to_string())?;
        win.set_focus().map_err(|e| e.to_string())?;
        return Ok(());
    }

    let url = format!("index.html?window=settings&tab={tab_name}");
    let win = WebviewWindowBuilder::new(&app, "settings", WebviewUrl::App(url.into()))
        .title("Glasspad Settings")
        .inner_size(640.0, 520.0)
        .min_inner_size(460.0, 360.0)
        .decorations(false)
        .resizable(true)
        .skip_taskbar(true)
        .center()
        .build()
        .map_err(|e| e.to_string())?;

    let _ = win.set_focus();
    Ok(())
}
