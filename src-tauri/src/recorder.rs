//! Recording session orchestrator, floating bar / overlay management, and global hotkeys.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

use crate::config::{container_enum, generate_output_file, resolve_video_params, AppConfig};
use crate::state::{AppState, FinishedInfo, RecorderPhase, RecordingControl};
use crate::win::audio::{AudioCaptureEngine, AudioLevels, BLOCK_FRAMES_20MS, TARGET_SAMPLE_RATE};
use crate::win::capture::{CaptureTarget, WgcCapture};
use crate::win::com::{ComMtaGuard, WinRtMtaGuard};
use crate::win::d3d::{compute_physical_crop, BgraToNv12Processor, CropRect, D3dContext};
use crate::win::encoder::{EncoderBackend, EncoderConfig, MasterClock, MfVideoEncoder};
use crate::win::enumerate::list_monitors;
use crate::win::window_ext::{apply_dark_titlebar, exclude_from_capture};

pub const STATUS_EVENT: &str = "recnow://status";

pub fn emit_status(app: &AppHandle) {
    let state = app.state::<AppState>();
    let _ = app.emit(STATUS_EVENT, state.snapshot());
}

pub fn apply_window_native_styles(app: &AppHandle) {
    if let Some(main_win) = app.get_webview_window("main") {
        if let Ok(hwnd) = main_win.hwnd() {
            let _ = apply_dark_titlebar(hwnd.0 as isize);
        }
    }

    if let Some(bar) = app.get_webview_window("floating-bar") {
        if let Ok(hwnd) = bar.hwnd() {
            if let Err(e) = exclude_from_capture(hwnd.0 as isize) {
                log::warn!("exclude_from_capture on floating-bar failed: {e}");
            }
        }
        position_floating_bar(&bar);
    }
}

fn position_floating_bar(bar: &tauri::WebviewWindow) {
    if let Ok(monitors) = list_monitors() {
        let primary = monitors
            .iter()
            .find(|m| m.is_primary)
            .or_else(|| monitors.first());
        if let Some(m) = primary {
            let bar_w = (280.0 * m.scale_factor) as i32;
            let bar_h = (44.0 * m.scale_factor) as i32;
            let margin_bottom = (64.0 * m.scale_factor) as i32;
            let x = m.x + (m.width as i32 - bar_w) / 2;
            let y = m.y + m.height as i32 - bar_h - margin_bottom;
            let _ = bar.set_position(PhysicalPosition::new(x, y));
        }
    }
}

pub fn resolve_capture_target(cfg: &AppConfig) -> Result<(CaptureTarget, Option<CropRect>), String> {
    let monitors = list_monitors().map_err(|e| format!("Failed to list monitors: {e}"))?;
    let pick_monitor = |id: Option<&str>| {
        if let Some(target_id) = id {
            if let Some(m) = monitors.iter().find(|m| m.id == target_id) {
                return Some(m);
            }
        }
        monitors
            .iter()
            .find(|m| m.is_primary)
            .or_else(|| monitors.first())
    };

    match cfg.source.mode.as_str() {
        "window" => {
            let hwnd = cfg
                .source
                .window_hwnd
                .ok_or_else(|| "No window selected.".to_string())?;
            Ok((CaptureTarget::Window(hwnd), None))
        }
        "region" => {
            let region = cfg
                .source
                .last_region
                .as_ref()
                .ok_or_else(|| "No region selected. Click Change Area first.".to_string())?;
            let monitor = pick_monitor(Some(region.monitor_id.as_str()))
                .ok_or_else(|| "No monitors available.".to_string())?;
            let crop = compute_physical_crop(region, monitor.width, monitor.height);
            Ok((CaptureTarget::Monitor(monitor.hmonitor), Some(crop)))
        }
        _ => {
            let monitor = pick_monitor(cfg.source.monitor_id.as_deref())
                .ok_or_else(|| "No monitors available.".to_string())?;
            Ok((CaptureTarget::Monitor(monitor.hmonitor), None))
        }
    }
}

fn show_main_hide_bar(app: &AppHandle) {
    if let Some(bar) = app.get_webview_window("floating-bar") {
        let _ = bar.hide();
    }
    if let Some(main_win) = app.get_webview_window("main") {
        let _ = main_win.show();
        let _ = main_win.unminimize();
        let _ = main_win.set_focus();
    }
}

pub fn start_recording(app: &AppHandle) -> Result<(), String> {
    let state = app.state::<AppState>();
    let phase = state.phase();
    if !matches!(phase, RecorderPhase::Idle | RecorderPhase::Finished) {
        return Err("Recorder is already active.".to_string());
    }

    let cfg = state.config.lock().unwrap_or_else(|p| p.into_inner()).clone();
    let (target, crop) = resolve_capture_target(&cfg)?;

    // Ensure preview and idle audio monitoring are completely stopped before capture starts.
    state.stop_preview();
    state.stop_idle_audio();

    state.set_error(None);
    state.set_warning(None);
    state.set_finished(None);
    state.elapsed_ms.store(0, Ordering::Relaxed);
    state
        .countdown_remaining
        .store(cfg.countdown_sec, Ordering::Relaxed);

    let stop_flag = Arc::new(AtomicBool::new(false));
    let pause_flag = Arc::new(AtomicBool::new(false));
    let cancel_flag = Arc::new(AtomicBool::new(false));
    let audio_levels = Arc::new(Mutex::new(AudioLevels::default()));

    let stop_t = Arc::clone(&stop_flag);
    let pause_t = Arc::clone(&pause_flag);
    let cancel_t = Arc::clone(&cancel_flag);
    let levels_t = Arc::clone(&audio_levels);

    // Hide main window and display the excluded floating bar.
    if let Some(main_win) = app.get_webview_window("main") {
        let _ = main_win.hide();
    }
    if let Some(bar) = app.get_webview_window("floating-bar") {
        if let Ok(hwnd) = bar.hwnd() {
            let _ = exclude_from_capture(hwnd.0 as isize);
        }
        position_floating_bar(&bar);
        let _ = bar.show();
    }

    state.set_phase(if cfg.countdown_sec > 0 {
        RecorderPhase::Countdown
    } else {
        RecorderPhase::Recording
    });
    emit_status(app);

    let app_thread = app.clone();
    let handle = thread::spawn(move || {
        run_recording_worker(
            app_thread, cfg, target, crop, stop_t, pause_t, cancel_t, levels_t,
        );
    });

    *state
        .active_control
        .lock()
        .unwrap_or_else(|p| p.into_inner()) = Some(RecordingControl {
        stop_flag,
        pause_flag,
        cancel_flag,
        audio_levels,
        thread: Some(handle),
    });

    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn run_recording_worker(
    app: AppHandle,
    cfg: AppConfig,
    target: CaptureTarget,
    crop: Option<CropRect>,
    stop_flag: Arc<AtomicBool>,
    pause_flag: Arc<AtomicBool>,
    cancel_flag: Arc<AtomicBool>,
    audio_levels: Arc<Mutex<AudioLevels>>,
) {
    let state = app.state::<AppState>();

    // 1) Optional Countdown phase
    if cfg.countdown_sec > 0 {
        for sec in (1..=cfg.countdown_sec).rev() {
            state.countdown_remaining.store(sec, Ordering::Relaxed);
            emit_status(&app);
            let deadline = Instant::now() + Duration::from_secs(1);
            while Instant::now() < deadline {
                if cancel_flag.load(Ordering::SeqCst) || stop_flag.load(Ordering::SeqCst) {
                    state.countdown_remaining.store(0, Ordering::Relaxed);
                    state.set_phase(RecorderPhase::Idle);
                    *state
                        .active_control
                        .lock()
                        .unwrap_or_else(|p| p.into_inner()) = None;
                    show_main_hide_bar(&app);
                    emit_status(&app);
                    return;
                }
                thread::sleep(Duration::from_millis(25));
            }
        }
        state.countdown_remaining.store(0, Ordering::Relaxed);
    }

    // 2) Initialize COM/WinRT MTA, D3D11, WGC, Encoder, Audio
    let result = (|| -> Result<FinishedInfo, String> {
        let _com = ComMtaGuard::new().map_err(|e| format!("COM init failed: {e}"))?;
        let _winrt = WinRtMtaGuard::new().map_err(|e| format!("WinRT init failed: {e}"))?;
        let d3d = D3dContext::new().map_err(|e| format!("D3D11 init failed: {e}"))?;

        let mut capture = WgcCapture::new_with_crop(&d3d, target, crop, cfg.show_cursor)
            .map_err(|e| format!("Capture init failed: {e}"))?;
        let (src_w, src_h) = capture.size();
        let (out_w, out_h, fps, bitrate) = resolve_video_params(&cfg, src_w, src_h);
        let container_mode = container_enum(&cfg);
        let enable_audio = cfg.audio.system_enabled || cfg.audio.mic_enabled;
        let out_path = generate_output_file(&cfg);

        let mut encoder = MfVideoEncoder::new(
            &d3d,
            &EncoderConfig {
                output_path: out_path.clone(),
                width: out_w,
                height: out_h,
                fps,
                bitrate,
                container_mode,
                allow_hardware: true,
                enable_audio,
            },
        )
        .map_err(|e| format!("Encoder init failed: {e}"))?;

        if encoder.backend == EncoderBackend::SoftwareFallback {
            log::warn!("Hardware encoder unavailable — using software fallback");
            state.set_warning(Some(
                "Hardware encoder unavailable — using software fallback".to_string(),
            ));
        }

        let mut nv12_ring = Vec::with_capacity(4);
        for _ in 0..4 {
            nv12_ring.push(
                d3d.create_nv12_texture(out_w, out_h)
                    .map_err(|e| format!("NV12 texture alloc failed: {e}"))?,
            );
        }
        let mut vp = BgraToNv12Processor::new(&d3d, src_w, src_h, out_w, out_h)
            .map_err(|e| format!("VideoProcessor init failed: {e}"))?;

        capture
            .start()
            .map_err(|e| format!("Capture start failed: {e}"))?;
        let wait_start = Instant::now();
        while capture.latest_frame().is_none() && wait_start.elapsed() < Duration::from_secs(2) {
            thread::sleep(Duration::from_millis(5));
        }

        let mut audio = if enable_audio {
            Some(AudioCaptureEngine::start(
                cfg.audio.system_enabled,
                cfg.audio.mic_enabled,
                cfg.audio.mic_device_id.clone(),
            ))
        } else {
            None
        };

        state.set_phase(RecorderPhase::Recording);
        emit_status(&app);

        let mut clock = MasterClock::new();
        let frame_interval = Duration::from_nanos(1_000_000_000 / fps as u64);
        let video_dur_100ns = (10_000_000 / fps) as i64;
        let audio_interval = Duration::from_millis(20);
        let audio_dur_100ns: i64 = 200_000;

        let mut next_video = Instant::now();
        let mut next_audio = Instant::now();
        let mut next_emit = Instant::now();
        let mut video_frames: u64 = 0;
        let mut audio_blocks: u64 = 0;
        let mut warned_disconnect = false;
        let mut last_converted_frame_count: u64 = 0;
        let mut last_nv12_idx: usize = 0;
        let mut has_converted_frame = false;

        while !stop_flag.load(Ordering::Relaxed) && !capture.is_closed() {
            let want_pause = pause_flag.load(Ordering::Relaxed);
            if want_pause && !clock.is_paused() {
                clock.pause();
                state.set_phase(RecorderPhase::Paused);
                emit_status(&app);
            } else if !want_pause && clock.is_paused() {
                if let Some(a) = audio.as_ref() {
                    a.drain_buffers();
                }
                clock.resume();
                let now = Instant::now();
                next_video = now;
                next_audio = now;
                state.set_phase(RecorderPhase::Recording);
                emit_status(&app);
            }

            if clock.is_paused() {
                if let Some(a) = audio.as_ref() {
                    a.drain_buffers();
                }
                thread::sleep(Duration::from_millis(20));
                continue;
            }

            let now = Instant::now();
            if now >= next_video {
                if let Some((bgra, fw, fh, frame_count)) = capture.latest_frame() {
                    // Skip GPU BGRA->NV12 conversion when screen content has not changed.
                    if !has_converted_frame || frame_count != last_converted_frame_count {
                        if vp.in_size != (fw, fh) {
                            vp = BgraToNv12Processor::new(&d3d, fw, fh, out_w, out_h)
                                .map_err(|e| format!("VP resize failed: {e}"))?;
                        }
                        last_nv12_idx = (video_frames as usize) % nv12_ring.len();
                        vp.convert(&bgra, &nv12_ring[last_nv12_idx])
                            .map_err(|e| format!("VP convert failed: {e}"))?;
                        last_converted_frame_count = frame_count;
                        has_converted_frame = true;
                    }
                    encoder
                        .write_nv12_texture(
                            &d3d,
                            &nv12_ring[last_nv12_idx],
                            clock.pts_100ns(),
                            video_dur_100ns,
                        )
                        .map_err(|e| format!("Video write failed: {e}"))?;
                    video_frames += 1;
                }
                next_video += frame_interval;
                if next_video < now {
                    next_video = now;
                }
            }

            if now >= next_audio {
                if let Some(a) = audio.as_ref() {
                    let levels = a.levels();
                    *audio_levels.lock().unwrap_or_else(|p| p.into_inner()) = levels;
                    if !warned_disconnect && (levels.system_disconnected || levels.mic_disconnected)
                    {
                        warned_disconnect = true;
                        log::warn!("Audio device disconnected — continuing with silence");
                        state.set_warning(Some(
                            "Audio device disconnected — recording continued with silence"
                                .to_string(),
                        ));
                    }
                    let pcm = a.pop_mixed_20ms_i16(cfg.audio.system_gain, cfg.audio.mic_gain);
                    let expected_pts = (audio_blocks as i64 * BLOCK_FRAMES_20MS as i64 * 10_000_000)
                        / TARGET_SAMPLE_RATE as i64;
                    let clock_pts = clock.pts_100ns();
                    let pts = if (clock_pts - expected_pts).abs() > 400_000 {
                        clock_pts
                    } else {
                        expected_pts
                    };
                    encoder
                        .write_audio_pcm_i16(&pcm, pts, audio_dur_100ns)
                        .map_err(|e| format!("Audio write failed: {e}"))?;
                    audio_blocks += 1;
                }
                next_audio += audio_interval;
                if next_audio < now {
                    next_audio = now;
                }
            }

            if now >= next_emit {
                let elapsed_ms = clock.elapsed_active().as_millis() as u64;
                state.elapsed_ms.store(elapsed_ms, Ordering::Relaxed);
                emit_status(&app);
                next_emit = now + Duration::from_millis(250);
            }

            let next_wake = next_video.min(next_audio).min(next_emit);
            let now_after = Instant::now();
            if next_wake > now_after {
                thread::sleep((next_wake - now_after).min(Duration::from_millis(10)));
            }
        }

        // 3) Finalizing phase
        state.set_phase(RecorderPhase::Finalizing);
        emit_status(&app);

        let duration_sec = clock.elapsed_active().as_secs_f64();
        let backend_label = format!("{:?}", encoder.backend);
        let container_label = format!("{:?}", encoder.container);

        capture.stop();
        if let Some(mut a) = audio.take() {
            a.stop();
        }
        encoder
            .finalize()
            .map_err(|e| format!("Finalize failed: {e}"))?;

        let file_size_bytes = std::fs::metadata(&out_path).map(|m| m.len()).unwrap_or(0);
        let file_name = out_path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();

        Ok(FinishedInfo {
            file_path: out_path.to_string_lossy().to_string(),
            file_name,
            duration_sec,
            file_size_bytes,
            backend: backend_label,
            container: container_label,
        })
    })();

    *state
        .active_control
        .lock()
        .unwrap_or_else(|p| p.into_inner()) = None;

    match result {
        Ok(info) => {
            log::info!(
                "Recording finished: {} ({:.2}s, {} bytes)",
                info.file_path,
                info.duration_sec,
                info.file_size_bytes
            );
            state.set_finished(Some(info));
            state.set_phase(RecorderPhase::Finished);
        }
        Err(err) => {
            log::error!("Recording failed: {err}");
            state.set_error(Some(err));
            state.set_phase(RecorderPhase::Idle);
        }
    }

    show_main_hide_bar(&app);
    emit_status(&app);
}

pub fn stop_recording(app: &AppHandle) -> Result<(), String> {
    let state = app.state::<AppState>();
    if let Some(ctrl) = state
        .active_control
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .as_ref()
    {
        ctrl.stop_flag.store(true, Ordering::SeqCst);
        return Ok(());
    }
    Ok(())
}

pub fn cancel_countdown(app: &AppHandle) -> Result<(), String> {
    let state = app.state::<AppState>();
    if state.phase() == RecorderPhase::Countdown {
        if let Some(ctrl) = state
            .active_control
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .as_ref()
        {
            ctrl.cancel_flag.store(true, Ordering::SeqCst);
        }
    }
    Ok(())
}

pub fn toggle_pause(app: &AppHandle) -> Result<(), String> {
    let state = app.state::<AppState>();
    let phase = state.phase();
    if !matches!(phase, RecorderPhase::Recording | RecorderPhase::Paused) {
        return Ok(());
    }
    if let Some(ctrl) = state
        .active_control
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .as_ref()
    {
        let prev = ctrl.pause_flag.load(Ordering::SeqCst);
        ctrl.pause_flag.store(!prev, Ordering::SeqCst);
    }
    Ok(())
}

pub fn toggle_record(app: &AppHandle) -> Result<(), String> {
    let state = app.state::<AppState>();
    match state.phase() {
        RecorderPhase::Idle | RecorderPhase::Finished => start_recording(app),
        RecorderPhase::Countdown => cancel_countdown(app),
        RecorderPhase::Recording | RecorderPhase::Paused => stop_recording(app),
        _ => Ok(()),
    }
}

pub fn reset_to_idle(app: &AppHandle) -> Result<(), String> {
    let state = app.state::<AppState>();
    if !state.is_busy() {
        state.set_finished(None);
        state.set_error(None);
        state.set_warning(None);
        state.set_phase(RecorderPhase::Idle);
        emit_status(app);
    }
    Ok(())
}

pub fn open_region_overlay(app: &AppHandle, monitor_id: Option<String>) -> Result<(), String> {
    let state = app.state::<AppState>();
    state.stop_preview();

    let monitors = list_monitors().map_err(|e| e.to_string())?;
    let monitor = monitor_id
        .as_deref()
        .and_then(|id| monitors.iter().find(|m| m.id == id))
        .or_else(|| monitors.iter().find(|m| m.is_primary))
        .or_else(|| monitors.first())
        .ok_or_else(|| "No monitor found.".to_string())?;

    if let Some(existing) = app.get_webview_window("region-overlay") {
        let _ = existing.close();
    }

    let logical_w = monitor.width as f64 / monitor.scale_factor;
    let logical_h = monitor.height as f64 / monitor.scale_factor;

    let overlay = WebviewWindowBuilder::new(
        app,
        "region-overlay",
        WebviewUrl::App("index.html".into()),
    )
    .title("Select Region")
    .decorations(false)
    .transparent(true)
    .always_on_top(true)
    .skip_taskbar(true)
    .resizable(false)
    .inner_size(logical_w, logical_h)
    .position(
        monitor.x as f64 / monitor.scale_factor,
        monitor.y as f64 / monitor.scale_factor,
    )
    .build()
    .map_err(|e| format!("Failed to create region overlay: {e}"))?;

    if let Ok(hwnd) = overlay.hwnd() {
        let _ = exclude_from_capture(hwnd.0 as isize);
    }

    if let Some(main_win) = app.get_webview_window("main") {
        let _ = main_win.hide();
    }

    state.set_phase(RecorderPhase::SelectingRegion);
    emit_status(app);
    Ok(())
}

pub fn close_region_overlay(app: &AppHandle) {
    if let Some(overlay) = app.get_webview_window("region-overlay") {
        let _ = overlay.close();
    }
    if let Some(main_win) = app.get_webview_window("main") {
        let _ = main_win.show();
        let _ = main_win.set_focus();
    }
}

pub fn register_hotkeys(app: &AppHandle, cfg: &AppConfig) {
    let gs = app.global_shortcut();
    let _ = gs.unregister_all();

    let rec_key = cfg.hotkeys.toggle_record.trim().to_string();
    if !rec_key.is_empty() {
        let app_c = app.clone();
        if let Err(e) = gs.on_shortcut(rec_key.as_str(), move |_app, _shortcut, event| {
            if event.state() == ShortcutState::Pressed {
                let _ = toggle_record(&app_c);
            }
        }) {
            log::warn!("Failed to register record hotkey '{rec_key}': {e}");
        }
    }

    let pause_key = cfg.hotkeys.toggle_pause.trim().to_string();
    if !pause_key.is_empty() {
        let app_c = app.clone();
        if let Err(e) = gs.on_shortcut(pause_key.as_str(), move |_app, _shortcut, event| {
            if event.state() == ShortcutState::Pressed {
                let _ = toggle_pause(&app_c);
            }
        }) {
            log::warn!("Failed to register pause hotkey '{pause_key}': {e}");
        }
    }
}
