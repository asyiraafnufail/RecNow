//! Tauri IPC command endpoints.

use std::path::Path;
use std::process::Command;

use serde::{Deserialize, Serialize};
use tauri::ipc::Channel;
use tauri::{AppHandle, State};
use tauri_plugin_opener::OpenerExt;

use crate::config::{self, AppConfig};
use crate::logging;
use crate::recorder;
use crate::state::{AppState, RecorderPhase, StatusSnapshot};
use crate::win::audio::{AudioCaptureEngine, AudioLevels};
use crate::win::d3d::LogicalRegion;
use crate::win::enumerate::{
    list_audio_inputs, list_monitors, list_windows, AudioInputDevice, MonitorInfo, WindowInfo,
};
use crate::win::preview::PreviewSession;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SourceList {
    pub monitors: Vec<MonitorInfo>,
    pub windows: Vec<WindowInfo>,
    pub audio_inputs: Vec<AudioInputDevice>,
}

#[tauri::command]
pub fn list_sources() -> Result<SourceList, String> {
    let monitors = list_monitors().map_err(|e| e.to_string())?;
    let windows = list_windows().map_err(|e| e.to_string())?;
    let audio_inputs = list_audio_inputs().map_err(|e| e.to_string())?;
    Ok(SourceList {
        monitors,
        windows,
        audio_inputs,
    })
}

#[tauri::command]
pub fn get_config(state: State<'_, AppState>) -> AppConfig {
    state.config.lock().unwrap_or_else(|p| p.into_inner()).clone()
}

#[tauri::command]
pub fn save_config(
    app: AppHandle,
    state: State<'_, AppState>,
    new_config: AppConfig,
) -> Result<(), String> {
    config::save_config(&new_config)?;
    let hotkeys_changed = {
        let mut guard = state.config.lock().unwrap_or_else(|p| p.into_inner());
        let changed = guard.hotkeys.toggle_record != new_config.hotkeys.toggle_record
            || guard.hotkeys.toggle_pause != new_config.hotkeys.toggle_pause;
        *guard = new_config.clone();
        changed
    };
    if hotkeys_changed {
        recorder::register_hotkeys(&app, &new_config);
    }
    Ok(())
}

#[tauri::command]
pub fn get_status(state: State<'_, AppState>) -> StatusSnapshot {
    state.snapshot()
}

#[tauri::command]
pub fn start_preview(
    state: State<'_, AppState>,
    on_frame: Channel<Vec<u8>>,
) -> Result<(), String> {
    if state.is_busy() {
        return Ok(());
    }
    state.stop_preview();

    let cfg = state.config.lock().unwrap_or_else(|p| p.into_inner()).clone();
    let (target, crop) = recorder::resolve_capture_target(&cfg)?;
    let session = PreviewSession::start_channel(target, crop, cfg.show_cursor, on_frame);
    *state.preview.lock().unwrap_or_else(|p| p.into_inner()) = Some(session);
    Ok(())
}

#[tauri::command]
pub fn stop_preview(state: State<'_, AppState>) {
    state.stop_preview();
}

#[tauri::command]
pub fn start_audio_monitor(state: State<'_, AppState>) {
    if state.is_busy() {
        return;
    }
    state.stop_idle_audio();
    let cfg = state.config.lock().unwrap_or_else(|p| p.into_inner()).clone();
    if cfg.audio.system_enabled || cfg.audio.mic_enabled {
        let engine = AudioCaptureEngine::start(
            cfg.audio.system_enabled,
            cfg.audio.mic_enabled,
            cfg.audio.mic_device_id,
        );
        *state.idle_audio.lock().unwrap_or_else(|p| p.into_inner()) = Some(engine);
    }
}

#[tauri::command]
pub fn stop_audio_monitor(state: State<'_, AppState>) {
    state.stop_idle_audio();
}

#[tauri::command]
pub fn get_audio_levels(state: State<'_, AppState>) -> AudioLevels {
    state.current_audio_levels()
}

#[tauri::command]
pub fn open_region_selector(app: AppHandle, monitor_id: Option<String>) -> Result<(), String> {
    recorder::open_region_overlay(&app, monitor_id)
}

#[tauri::command]
pub fn confirm_region(
    app: AppHandle,
    state: State<'_, AppState>,
    region: LogicalRegion,
) -> Result<(), String> {
    let mut cfg = state.config.lock().unwrap_or_else(|p| p.into_inner()).clone();
    cfg.source.mode = "region".to_string();
    cfg.source.monitor_id = Some(region.monitor_id.clone());
    cfg.source.last_region = Some(region);
    config::save_config(&cfg)?;
    *state.config.lock().unwrap_or_else(|p| p.into_inner()) = cfg;
    state.set_phase(RecorderPhase::Idle);
    recorder::close_region_overlay(&app);
    recorder::emit_status(&app);
    Ok(())
}

#[tauri::command]
pub fn cancel_region(app: AppHandle, state: State<'_, AppState>) {
    state.set_phase(RecorderPhase::Idle);
    recorder::close_region_overlay(&app);
    recorder::emit_status(&app);
}

#[tauri::command]
pub fn start_recording(app: AppHandle) -> Result<(), String> {
    recorder::start_recording(&app)
}

#[tauri::command]
pub fn stop_recording(app: AppHandle) -> Result<(), String> {
    recorder::stop_recording(&app)
}

#[tauri::command]
pub fn toggle_pause(app: AppHandle) -> Result<(), String> {
    recorder::toggle_pause(&app)
}

#[tauri::command]
pub fn cancel_countdown(app: AppHandle) -> Result<(), String> {
    recorder::cancel_countdown(&app)
}

#[tauri::command]
pub fn reset_finished(app: AppHandle) -> Result<(), String> {
    recorder::reset_to_idle(&app)
}

#[tauri::command]
pub fn open_output_folder(state: State<'_, AppState>) -> Result<(), String> {
    let cfg = state.config.lock().unwrap_or_else(|p| p.into_inner()).clone();
    let dir = config::effective_output_dir(&cfg);
    let _ = std::fs::create_dir_all(&dir);
    Command::new("explorer")
        .arg(&dir)
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub fn open_log_folder() -> Result<(), String> {
    let dir = logging::app_data_dir();
    let _ = std::fs::create_dir_all(&dir);
    Command::new("explorer")
        .arg(&dir)
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub fn play_file(app: AppHandle, path: String) -> Result<(), String> {
    app.opener()
        .open_path(&path, None::<&str>)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn reveal_file(path: String) -> Result<(), String> {
    if !Path::new(&path).exists() {
        return Err("File does not exist.".to_string());
    }
    Command::new("explorer")
        .arg(format!("/select,{path}"))
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub fn delete_file(path: String) -> Result<(), String> {
    let p = Path::new(&path);
    let is_mp4 = p
        .extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.eq_ignore_ascii_case("mp4"))
        .unwrap_or(false);
    if !is_mp4 {
        return Err("Only .mp4 recording files can be deleted.".to_string());
    }
    if p.exists() {
        std::fs::remove_file(p).map_err(|e| e.to_string())?;
    }
    Ok(())
}
