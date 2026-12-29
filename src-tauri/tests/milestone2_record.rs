#[cfg(windows)]
#[test]
fn milestone2_unit_checks() {
    use recnow_lib::win::encoder::{compute_output_dimensions, MasterClock, QualityPreset};
    use std::time::Duration;

    // Balanced (max 1920x1080) from Retina 2560x1600 preserves 16:10 aspect ratio and stays even.
    let (bw, bh) = compute_output_dimensions(2560, 1600, QualityPreset::Balanced);
    assert!(bw <= 1920 && bh <= 1080);
    assert_eq!(bw % 2, 0);
    assert_eq!(bh % 2, 0);
    assert_eq!((bw, bh), (1728, 1080));

    // Light (max 1280x720) from 2560x1600.
    let (lw, lh) = compute_output_dimensions(2560, 1600, QualityPreset::Light);
    assert!(lw <= 1280 && lh <= 720);
    assert_eq!((lw, lh), (1152, 720));

    // High (native, even).
    let (hw, hh) = compute_output_dimensions(2561, 1601, QualityPreset::High);
    assert_eq!((hw, hh), (2560, 1600));

    // No upscale for smaller sources.
    let (sw, sh) = compute_output_dimensions(800, 600, QualityPreset::Balanced);
    assert_eq!((sw, sh), (800, 600));

    // MasterClock pause/resume excludes paused duration from PTS.
    let mut clock = MasterClock::new();
    std::thread::sleep(Duration::from_millis(50));
    clock.pause();
    let paused_pts = clock.pts_100ns();
    std::thread::sleep(Duration::from_millis(80));
    assert!((clock.pts_100ns() - paused_pts).abs() < 10_000);
    clock.resume();
    std::thread::sleep(Duration::from_millis(40));
    let resumed_pts = clock.pts_100ns();
    assert!(resumed_pts > paused_pts + 200_000);
}

#[cfg(windows)]
#[test]
fn milestone2_record_15s_and_sw_fallback() {
    use recnow_lib::win::capture::CaptureTarget;
    use recnow_lib::win::com::{ComMtaGuard, WinRtMtaGuard};
    use recnow_lib::win::d3d::D3dContext;
    use recnow_lib::win::encoder::{record_video_only, ContainerMode, EncoderBackend, QualityPreset};
    use recnow_lib::win::enumerate::list_monitors;
    use std::path::PathBuf;
    use std::time::Duration;
    use windows::Win32::UI::HiDpi::{
        SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
    };

    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }

    let _com = ComMtaGuard::new().expect("ComMtaGuard failed");
    let _winrt = WinRtMtaGuard::new().expect("WinRtMtaGuard failed");

    let monitors = list_monitors().expect("list_monitors failed");
    let primary = monitors
        .iter()
        .find(|m| m.is_primary)
        .unwrap_or(&monitors[0]);
    println!(
        "Target monitor: {} ({}x{} @ {:.2}x)",
        primary.id, primary.width, primary.height, primary.scale_factor
    );

    let d3d = D3dContext::new().expect("D3dContext::new failed");

    // 1) 15-second hardware fMP4 recording to %USERPROFILE%\Videos\RecNow\milestone2_test.mp4
    let user_profile = std::env::var("USERPROFILE").expect("USERPROFILE missing");
    let out_path = PathBuf::from(user_profile)
        .join("Videos")
        .join("RecNow")
        .join("milestone2_test.mp4");

    println!("Recording 15s (Balanced / fMP4 / Hardware preferred)...");
    let report = record_video_only(
        &d3d,
        CaptureTarget::Monitor(primary.hmonitor),
        out_path.clone(),
        QualityPreset::Balanced,
        ContainerMode::Fmp4,
        true,
        true,
        Duration::from_secs(15),
    )
    .expect("15s hardware recording failed");

    let bytes = std::fs::read(&report.output_path).expect("failed to read output mp4");
    let has_ftyp = bytes.windows(4).any(|w| w == b"ftyp");
    let has_moof = bytes.windows(4).any(|w| w == b"moof");

    println!("=== 15s RECORDING REPORT ===");
    println!("  path:      {}", report.output_path.display());
    println!("  backend:   {:?}", report.backend);
    println!("  container: {:?}", report.container);
    println!("  size:      {}x{} @ {} fps", report.width, report.height, report.fps);
    println!("  frames:    {}", report.frames_written);
    println!("  duration:  {:.2}s", report.duration_sec);
    println!("  file_size: {} bytes ({:.2} MB)", bytes.len(), bytes.len() as f64 / 1_048_576.0);
    println!("  boxes:     ftyp={} moof={}", has_ftyp, has_moof);

    assert!(bytes.len() > 100_000, "Output mp4 too small: {}", bytes.len());
    assert!(has_ftyp, "MP4 missing ftyp box");
    if report.container == ContainerMode::Fmp4 {
        assert!(has_moof, "fMP4 missing moof fragment box");
    }

    // 2) 2-second software fallback smoke test in %TEMP%
    let sw_path = std::env::temp_dir().join("recnow_sw_test.mp4");
    println!("Recording 2s (Software fallback smoke test)...");
    let sw_report = record_video_only(
        &d3d,
        CaptureTarget::Monitor(primary.hmonitor),
        sw_path.clone(),
        QualityPreset::Light,
        ContainerMode::Fmp4,
        false,
        true,
        Duration::from_secs(2),
    )
    .expect("2s software fallback recording failed");

    let sw_len = std::fs::metadata(&sw_path).expect("sw mp4 missing").len();
    println!(
        "=== 2s SW FALLBACK REPORT === backend={:?} container={:?} frames={} bytes={}",
        sw_report.backend, sw_report.container, sw_report.frames_written, sw_len
    );
    assert_eq!(sw_report.backend, EncoderBackend::SoftwareFallback);
    assert!(sw_len > 10_000, "SW fallback mp4 too small: {}", sw_len);
    let _ = std::fs::remove_file(&sw_path);
}
