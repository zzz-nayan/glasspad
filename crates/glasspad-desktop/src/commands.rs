use std::sync::Arc;
use tauri::State;

use crate::state::{DesktopState, StatusPayload};

#[tauri::command]
pub fn get_status(state: State<'_, Arc<DesktopState>>) -> StatusPayload {
    state.status()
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
