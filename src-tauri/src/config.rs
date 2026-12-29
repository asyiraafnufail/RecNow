//! Application configuration stored at `%APPDATA%\cv.rafanuf.recnow\config.json`.

use std::path::PathBuf;

use chrono::Local;
use serde::{Deserialize, Serialize};

use crate::logging::app_data_dir;
use crate::win::d3d::LogicalRegion;
use crate::win::encoder::{compute_output_dimensions, ContainerMode, QualityPreset};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SourceConfig {
    pub mode: String, // "screen" | "window" | "region"
    pub monitor_id: Option<String>,
    pub window_hwnd: Option<isize>,
    pub last_region: Option<LogicalRegion>,
}

impl Default for SourceConfig {
    fn default() -> Self {
        Self {
            mode: "screen".to_string(),
            monitor_id: None,
            window_hwnd: None,
            last_region: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioConfig {
    pub system_enabled: bool,
    pub system_gain: f32,
    pub mic_enabled: bool,
    pub mic_device_id: Option<String>,
    pub mic_gain: f32,
}

impl Default for AudioConfig {
    fn default() -> Self {
        Self {
            system_enabled: true,
            system_gain: 1.0,
            mic_enabled: false,
            mic_device_id: None,
            mic_gain: 1.0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HotkeyConfig {
    pub toggle_record: String,
    pub toggle_pause: String,
}

impl Default for HotkeyConfig {
    fn default() -> Self {
        Self {
            toggle_record: "Ctrl+Alt+R".to_string(),
            toggle_pause: "Ctrl+Alt+P".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CustomQualityConfig {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub bitrate_mbps: u32,
}

impl Default for CustomQualityConfig {
    fn default() -> Self {
        Self {
            width: 1920,
            height: 1080,
            fps: 30,
            bitrate_mbps: 10,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    pub version: u32,
    pub output_dir: String,
    pub preset: String, // "light" | "balanced" | "high" | "custom"
    #[serde(default)]
    pub custom_quality: CustomQualityConfig,
    pub show_cursor: bool,
    pub countdown_sec: u32, // 0 | 3
    pub close_to_tray: bool,
    pub container_mode: String, // "fmp4" | "mp4"
    pub source: SourceConfig,
    pub audio: AudioConfig,
    pub hotkeys: HotkeyConfig,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            version: 1,
            output_dir: String::new(),
            preset: "balanced".to_string(),
            custom_quality: CustomQualityConfig::default(),
            show_cursor: true,
            countdown_sec: 3,
            close_to_tray: false,
            container_mode: "fmp4".to_string(),
            source: SourceConfig::default(),
            audio: AudioConfig::default(),
            hotkeys: HotkeyConfig::default(),
        }
    }
}

pub fn config_file_path() -> PathBuf {
    app_data_dir().join("config.json")
}

pub fn load_config() -> AppConfig {
    let path = config_file_path();
    let Ok(raw) = std::fs::read_to_string(&path) else {
        return AppConfig::default();
    };
    serde_json::from_str::<AppConfig>(&raw).unwrap_or_default()
}

pub fn save_config(cfg: &AppConfig) -> Result<(), String> {
    let dir = app_data_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let json = serde_json::to_string_pretty(cfg).map_err(|e| e.to_string())?;
    std::fs::write(config_file_path(), json).map_err(|e| e.to_string())
}

pub fn effective_output_dir(cfg: &AppConfig) -> PathBuf {
    let trimmed = cfg.output_dir.trim();
    if !trimmed.is_empty() {
        return PathBuf::from(trimmed);
    }
    let user_profile = std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    user_profile.join("Videos").join("RecNow")
}

pub fn generate_output_file(cfg: &AppConfig) -> PathBuf {
    let dir = effective_output_dir(cfg);
    let stamp = Local::now().format("%Y-%m-%d_%H-%M-%S");
    dir.join(format!("RecNow_{stamp}.mp4"))
}

pub fn preset_enum(cfg: &AppConfig) -> QualityPreset {
    match cfg.preset.to_ascii_lowercase().as_str() {
        "light" => QualityPreset::Light,
        "high" => QualityPreset::High,
        _ => QualityPreset::Balanced,
    }
}

pub fn container_enum(cfg: &AppConfig) -> ContainerMode {
    match cfg.container_mode.to_ascii_lowercase().as_str() {
        "mp4" => ContainerMode::Mp4,
        _ => ContainerMode::Fmp4,
    }
}

/// Resolves `(out_w, out_h, fps, bitrate_bps)` respecting aspect ratio and no-upscale rules.
pub fn resolve_video_params(cfg: &AppConfig, src_w: u32, src_h: u32) -> (u32, u32, u32, u32) {
    if cfg.preset.eq_ignore_ascii_case("custom") {
        let max_w = cfg.custom_quality.width.clamp(320, 3840) as f64;
        let max_h = cfg.custom_quality.height.clamp(240, 2160) as f64;
        let sw = src_w.max(2) as f64;
        let sh = src_h.max(2) as f64;
        let scale = (max_w / sw).min(max_h / sh).min(1.0);
        let out_w = ((sw * scale).floor() as u32 & !1).max(2);
        let out_h = ((sh * scale).floor() as u32 & !1).max(2);
        let fps = cfg.custom_quality.fps.clamp(15, 60);
        let bitrate = cfg.custom_quality.bitrate_mbps.clamp(2, 30) * 1_000_000;
        (out_w, out_h, fps, bitrate)
    } else {
        let preset = preset_enum(cfg);
        let (out_w, out_h) = compute_output_dimensions(src_w, src_h, preset);
        (out_w, out_h, preset.fps(), preset.bitrate())
    }
}
