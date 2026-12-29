//! Shared application state machine and synchronization primitives.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use serde::{Deserialize, Serialize};

use crate::config::{load_config, AppConfig};
use crate::win::audio::{AudioCaptureEngine, AudioLevels};
use crate::win::preview::PreviewSession;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecorderPhase {
    Idle,
    SelectingRegion,
    Countdown,
    Recording,
    Paused,
    Finalizing,
    Finished,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FinishedInfo {
    pub file_path: String,
    pub file_name: String,
    pub duration_sec: f64,
    pub file_size_bytes: u64,
    pub backend: String,
    pub container: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StatusSnapshot {
    pub phase: RecorderPhase,
    pub countdown_remaining: u32,
    pub elapsed_sec: f64,
    pub warning: Option<String>,
    pub error: Option<String>,
    pub finished: Option<FinishedInfo>,
    pub audio_levels: AudioLevels,
}

pub struct RecordingControl {
    pub stop_flag: Arc<AtomicBool>,
    pub pause_flag: Arc<AtomicBool>,
    pub cancel_flag: Arc<AtomicBool>,
    pub audio_levels: Arc<Mutex<AudioLevels>>,
    pub thread: Option<JoinHandle<()>>,
}

pub struct AppState {
    pub config: Mutex<AppConfig>,
    pub phase: Mutex<RecorderPhase>,
    pub countdown_remaining: AtomicU32,
    pub elapsed_ms: AtomicU64,
    pub warning: Mutex<Option<String>>,
    pub error: Mutex<Option<String>>,
    pub finished: Mutex<Option<FinishedInfo>>,
    pub preview: Mutex<Option<PreviewSession>>,
    pub idle_audio: Mutex<Option<AudioCaptureEngine>>,
    pub active_control: Mutex<Option<RecordingControl>>,
}

impl AppState {
    pub fn new() -> Self {
        Self {
            config: Mutex::new(load_config()),
            phase: Mutex::new(RecorderPhase::Idle),
            countdown_remaining: AtomicU32::new(0),
            elapsed_ms: AtomicU64::new(0),
            warning: Mutex::new(None),
            error: Mutex::new(None),
            finished: Mutex::new(None),
            preview: Mutex::new(None),
            idle_audio: Mutex::new(None),
            active_control: Mutex::new(None),
        }
    }

    pub fn phase(&self) -> RecorderPhase {
        *self.phase.lock().unwrap_or_else(|p| p.into_inner())
    }

    pub fn set_phase(&self, next: RecorderPhase) {
        *self.phase.lock().unwrap_or_else(|p| p.into_inner()) = next;
    }

    pub fn is_busy(&self) -> bool {
        matches!(
            self.phase(),
            RecorderPhase::Countdown
                | RecorderPhase::Recording
                | RecorderPhase::Paused
                | RecorderPhase::Finalizing
        )
    }

    pub fn set_warning(&self, msg: Option<String>) {
        *self.warning.lock().unwrap_or_else(|p| p.into_inner()) = msg;
    }

    pub fn set_error(&self, msg: Option<String>) {
        *self.error.lock().unwrap_or_else(|p| p.into_inner()) = msg;
    }

    pub fn set_finished(&self, info: Option<FinishedInfo>) {
        *self.finished.lock().unwrap_or_else(|p| p.into_inner()) = info;
    }

    pub fn current_audio_levels(&self) -> AudioLevels {
        if let Some(ctrl) = self
            .active_control
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .as_ref()
        {
            return *ctrl.audio_levels.lock().unwrap_or_else(|p| p.into_inner());
        }
        if let Some(engine) = self.idle_audio.lock().unwrap_or_else(|p| p.into_inner()).as_ref() {
            return engine.levels();
        }
        AudioLevels::default()
    }

    pub fn snapshot(&self) -> StatusSnapshot {
        StatusSnapshot {
            phase: self.phase(),
            countdown_remaining: self.countdown_remaining.load(Ordering::Relaxed),
            elapsed_sec: self.elapsed_ms.load(Ordering::Relaxed) as f64 / 1000.0,
            warning: self.warning.lock().unwrap_or_else(|p| p.into_inner()).clone(),
            error: self.error.lock().unwrap_or_else(|p| p.into_inner()).clone(),
            finished: self.finished.lock().unwrap_or_else(|p| p.into_inner()).clone(),
            audio_levels: self.current_audio_levels(),
        }
    }

    pub fn stop_preview(&self) {
        if let Some(mut session) = self.preview.lock().unwrap_or_else(|p| p.into_inner()).take() {
            session.stop();
        }
    }

    pub fn stop_idle_audio(&self) {
        if let Some(mut engine) = self.idle_audio.lock().unwrap_or_else(|p| p.into_inner()).take() {
            engine.stop();
        }
    }
}

impl Default for AppState {
    fn default() -> Self {
        Self::new()
    }
}
