#[cfg(windows)]
#[test]
fn regression_window_closed_mid_recording() {
    use std::process::Command;
    use std::time::{Duration, Instant};

    use recnow_lib::win::capture::{CaptureTarget, WgcCapture};
    use recnow_lib::win::com::{ComMtaGuard, WinRtMtaGuard};
    use recnow_lib::win::d3d::{BgraToNv12Processor, D3dContext};
    use recnow_lib::win::encoder::{ContainerMode, EncoderConfig, MasterClock, MfVideoEncoder};
    use recnow_lib::win::enumerate::list_windows;
    use windows::Win32::UI::HiDpi::{
        SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
    };

    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }

    let _com = ComMtaGuard::new().expect("ComMtaGuard failed");
    let _winrt = WinRtMtaGuard::new().expect("WinRtMtaGuard failed");

    let mut child = Command::new("notepad.exe")
        .spawn()
        .expect("Failed to spawn notepad.exe");
    let child_pid = child.id();

    let wait_win = Instant::now();
    let mut target_hwnd = None;
    while wait_win.elapsed() < Duration::from_secs(4) {
        if let Ok(wins) = list_windows() {
            if let Some(w) = wins.iter().find(|w| w.process_id == child_pid && !w.is_minimized) {
                target_hwnd = Some(w.hwnd);
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(100));
    }

    let hwnd = match target_hwnd {
        Some(h) => h,
        None => {
            let _ = child.kill();
            let _ = child.wait();
            panic!("Notepad window did not appear within 4s");
        }
    };

    let d3d = D3dContext::new().expect("D3dContext::new failed");
    let mut capture = WgcCapture::new(&d3d, CaptureTarget::Window(hwnd), true)
        .expect("WgcCapture Window init failed");
    let (cw, ch) = capture.size();
    let out_w = (cw & !1).max(2);
    let out_h = (ch & !1).max(2);

    let out_path = std::env::temp_dir().join("recnow_m7_winclose.mp4");
    let mut encoder = MfVideoEncoder::new(
        &d3d,
        &EncoderConfig {
            output_path: out_path.clone(),
            width: out_w,
            height: out_h,
            fps: 30,
            bitrate: 4_000_000,
            container_mode: ContainerMode::Fmp4,
            allow_hardware: true,
            enable_audio: false,
        },
    )
    .expect("MfVideoEncoder::new failed");

    let nv12 = d3d.create_nv12_texture(out_w, out_h).expect("NV12 alloc failed");
    let mut vp = BgraToNv12Processor::new(&d3d, cw, ch, out_w, out_h).expect("VP init failed");

    capture.start().expect("capture start failed");
    let clock = MasterClock::new();
    let dur_100ns = (10_000_000 / 30) as i64;
    let mut frames = 0u64;
    let mut killed = false;
    let mut closed_detected = false;

    while clock.elapsed_active() < Duration::from_secs(4) {
        if !killed && clock.elapsed_active() >= Duration::from_millis(1500) {
            killed = true;
            let _ = child.kill();
            let _ = child.wait();
        }
        if capture.is_closed() {
            closed_detected = true;
            break;
        }
        if let Some((bgra, fw, fh, _)) = capture.latest_frame() {
            if (fw, fh) != vp.in_size {
                vp = BgraToNv12Processor::new(&d3d, fw, fh, out_w, out_h)
                    .expect("VP resize failed");
            }
            vp.convert(&bgra, &nv12).expect("VP convert failed");
            encoder
                .write_nv12_texture(&d3d, &nv12, clock.pts_100ns(), dur_100ns)
                .expect("write_nv12_texture failed");
            frames += 1;
        }
        std::thread::sleep(Duration::from_millis(33));
    }

    let _ = child.kill();
    let _ = child.wait();
    capture.stop();
    encoder.finalize().expect("finalize failed after window close");

    let bytes = std::fs::read(&out_path).expect("output mp4 missing");
    let has_ftyp = bytes.windows(4).any(|w| w == b"ftyp");
    let has_avc1 = bytes.windows(4).any(|w| w == b"avc1");
    let _ = std::fs::remove_file(&out_path);

    println!(
        "Window-close test: closed_detected={closed_detected}, frames={frames}, bytes={}, ftyp={has_ftyp}, avc1={has_avc1}",
        bytes.len()
    );
    assert!(closed_detected, "Expected WGC Closed event after killing target window");
    assert!(has_ftyp && has_avc1 && bytes.len() > 5_000);
}

#[cfg(windows)]
#[test]
#[ignore]
fn fmp4_crash_worker() {
    use std::time::Duration;

    use recnow_lib::win::capture::CaptureTarget;
    use recnow_lib::win::com::{ComMtaGuard, WinRtMtaGuard};
    use recnow_lib::win::d3d::D3dContext;
    use recnow_lib::win::encoder::{record_video_only, ContainerMode, QualityPreset};
    use recnow_lib::win::enumerate::list_monitors;

    let _com = ComMtaGuard::new().expect("ComMtaGuard failed");
    let _winrt = WinRtMtaGuard::new().expect("WinRtMtaGuard failed");
    let monitors = list_monitors().expect("list_monitors failed");
    let primary = monitors.iter().find(|m| m.is_primary).unwrap_or(&monitors[0]);
    let d3d = D3dContext::new().expect("D3dContext::new failed");
    let out_path = std::env::temp_dir().join("recnow_m7_crash.mp4");

    let _ = record_video_only(
        &d3d,
        CaptureTarget::Monitor(primary.hmonitor),
        out_path,
        QualityPreset::Light,
        ContainerMode::Fmp4,
        true,
        true,
        Duration::from_secs(10),
    );
}

#[cfg(windows)]
#[test]
fn regression_fmp4_crash_resilience_taskkill() {
    use std::process::Command;
    use std::time::Duration;

    let out_path = std::env::temp_dir().join("recnow_m7_crash.mp4");
    let _ = std::fs::remove_file(&out_path);

    let exe = std::env::current_exe().expect("current_exe failed");
    let mut child = Command::new(exe)
        .args(["--exact", "fmp4_crash_worker", "--ignored"])
        .spawn()
        .expect("Failed to spawn fmp4_crash_worker");
    let pid = child.id();

    std::thread::sleep(Duration::from_millis(3500));
    let status = Command::new("taskkill")
        .args(["/F", "/PID", &pid.to_string()])
        .status()
        .expect("taskkill failed");
    let _ = child.wait();
    println!("taskkill /F /PID {pid} status={status}");

    let bytes = std::fs::read(&out_path).expect("fMP4 file missing after taskkill");
    let has_ftyp = bytes.windows(4).any(|w| w == b"ftyp");
    let has_moof = bytes.windows(4).any(|w| w == b"moof");
    let _ = std::fs::remove_file(&out_path);

    println!(
        "taskkill fMP4 test: bytes={}, ftyp={has_ftyp}, moof={has_moof}",
        bytes.len()
    );
    assert!(bytes.len() > 30_000, "fMP4 too small after taskkill: {}", bytes.len());
    assert!(has_ftyp, "fMP4 missing ftyp box after taskkill");
    assert!(has_moof, "fMP4 missing moof fragment box after taskkill");
}

#[cfg(windows)]
#[test]
fn regression_hidpi_odd_region_and_sw_av_fallback() {
    use std::time::{Duration, Instant};

    use recnow_lib::win::audio::AudioCaptureEngine;
    use recnow_lib::win::capture::{CaptureTarget, WgcCapture};
    use recnow_lib::win::com::{ComMtaGuard, WinRtMtaGuard};
    use recnow_lib::win::d3d::{
        compute_physical_crop, BgraToNv12Processor, D3dContext, LogicalRegion,
    };
    use recnow_lib::win::encoder::{
        ContainerMode, EncoderBackend, EncoderConfig, MasterClock, MfVideoEncoder,
    };
    use recnow_lib::win::enumerate::list_monitors;
    use windows::Win32::UI::HiDpi::{
        SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
    };

    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }

    let _com = ComMtaGuard::new().expect("ComMtaGuard failed");
    let _winrt = WinRtMtaGuard::new().expect("WinRtMtaGuard failed");
    let monitors = list_monitors().expect("list_monitors failed");
    let primary = monitors.iter().find(|m| m.is_primary).unwrap_or(&monitors[0]);

    let odd_crop = compute_physical_crop(
        &LogicalRegion {
            monitor_id: primary.id.clone(),
            x: 111.3,
            y: 77.7,
            width: 333.5,
            height: 201.3,
            scale_factor: primary.scale_factor,
        },
        primary.width,
        primary.height,
    );
    assert_eq!(odd_crop.width % 2, 0);
    assert_eq!(odd_crop.height % 2, 0);
    assert!(odd_crop.width >= 64 && odd_crop.height >= 64);
    assert!(odd_crop.x + odd_crop.width <= primary.width);
    assert!(odd_crop.y + odd_crop.height <= primary.height);

    let d3d = D3dContext::new().expect("D3dContext::new failed");
    let mut capture =
        WgcCapture::new_with_crop(&d3d, CaptureTarget::Monitor(primary.hmonitor), Some(odd_crop), true)
            .expect("WgcCapture crop init failed");
    let (cw, ch) = capture.size();

    let out_path = std::env::temp_dir().join("recnow_m7_sw_av.mp4");
    let mut encoder = MfVideoEncoder::new(
        &d3d,
        &EncoderConfig {
            output_path: out_path.clone(),
            width: cw,
            height: ch,
            fps: 30,
            bitrate: 4_000_000,
            container_mode: ContainerMode::Fmp4,
            allow_hardware: false,
            enable_audio: true,
        },
    )
    .expect("SW H.264+AAC encoder init failed");
    assert_eq!(encoder.backend, EncoderBackend::SoftwareFallback);

    let nv12 = d3d.create_nv12_texture(cw, ch).expect("NV12 alloc failed");
    let vp = BgraToNv12Processor::new(&d3d, cw, ch, cw, ch).expect("VP init failed");
    capture.start().expect("capture start failed");
    let mut audio = AudioCaptureEngine::start(true, false, None);

    let clock = MasterClock::new();
    let mut next_video = Instant::now();
    let mut next_audio = Instant::now();
    let mut audio_blocks = 0i64;
    let mut video_frames = 0u64;

    while clock.elapsed_active() < Duration::from_secs(2) {
        let now = Instant::now();
        if now >= next_video {
            if let Some((bgra, _, _, _)) = capture.latest_frame() {
                vp.convert(&bgra, &nv12).expect("VP convert failed");
                encoder
                    .write_nv12_texture(&d3d, &nv12, clock.pts_100ns(), 333_333)
                    .expect("SW video write failed");
                video_frames += 1;
            }
            next_video += Duration::from_millis(33);
        }
        if now >= next_audio {
            let pcm = audio.pop_mixed_20ms_i16(1.0, 0.0);
            let pts = (audio_blocks * 960 * 10_000_000) / 48_000;
            encoder
                .write_audio_pcm_i16(&pcm, pts, 200_000)
                .expect("SW audio write failed");
            audio_blocks += 1;
            next_audio += Duration::from_millis(20);
        }
        std::thread::sleep(Duration::from_millis(2));
    }

    audio.stop();
    capture.stop();
    encoder.finalize().expect("SW A/V finalize failed");

    let bytes = std::fs::read(&out_path).expect("SW A/V mp4 missing");
    let has_ftyp = bytes.windows(4).any(|w| w == b"ftyp");
    let has_avc1 = bytes.windows(4).any(|w| w == b"avc1");
    let has_mp4a = bytes.windows(4).any(|w| w == b"mp4a");
    let _ = std::fs::remove_file(&out_path);

    println!(
        "SW A/V + odd HiDPI crop test: crop={odd_crop:?}, vframes={video_frames}, ablocks={audio_blocks}, bytes={}, ftyp={has_ftyp}, avc1={has_avc1}, mp4a={has_mp4a}",
        bytes.len()
    );
    assert!(has_ftyp && has_avc1 && has_mp4a);
}
