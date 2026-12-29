#[cfg(windows)]
#[test]
fn milestone4_dpi_crop_and_preview_units() {
    use recnow_lib::win::d3d::{
        compute_physical_crop, compute_preview_dimensions, CropRect, LogicalRegion,
    };

    // 1) 200% Retina scaling: logical (100, 80, 400, 225) -> physical (200, 160, 800, 450).
    let r200 = LogicalRegion {
        monitor_id: "\\\\.\\DISPLAY1".into(),
        x: 100.0,
        y: 80.0,
        width: 400.0,
        height: 225.0,
        scale_factor: 2.0,
    };
    assert_eq!(
        compute_physical_crop(&r200, 2560, 1600),
        CropRect {
            x: 200,
            y: 160,
            width: 800,
            height: 450,
        }
    );

    // 2) 150% DPI scaling with odd dimensions -> rounded down to even.
    let r150 = LogicalRegion {
        monitor_id: "\\\\.\\DISPLAY1".into(),
        x: 10.0,
        y: 10.0,
        width: 201.0,
        height: 101.0,
        scale_factor: 1.5,
    };
    let c150 = compute_physical_crop(&r150, 1920, 1080);
    assert_eq!(c150.width % 2, 0);
    assert_eq!(c150.height % 2, 0);
    assert_eq!((c150.x, c150.y, c150.width, c150.height), (15, 15, 300, 150));

    // 3) Clamping at monitor right/bottom edge.
    let r_edge = LogicalRegion {
        monitor_id: "\\\\.\\DISPLAY1".into(),
        x: 1200.0,
        y: 750.0,
        width: 300.0,
        height: 200.0,
        scale_factor: 2.0,
    };
    let c_edge = compute_physical_crop(&r_edge, 2560, 1600);
    assert!(c_edge.x + c_edge.width <= 2560);
    assert!(c_edge.y + c_edge.height <= 1600);

    // 4) Minimum 64x64 enforcement.
    let r_tiny = LogicalRegion {
        monitor_id: "\\\\.\\DISPLAY1".into(),
        x: 0.0,
        y: 0.0,
        width: 5.0,
        height: 5.0,
        scale_factor: 2.0,
    };
    let c_tiny = compute_physical_crop(&r_tiny, 2560, 1600);
    assert_eq!((c_tiny.width, c_tiny.height), (64, 64));

    // 5) Preview dimensions cap & no upscale.
    assert_eq!(compute_preview_dimensions(2560, 1600, 640), (640, 400));
    assert_eq!(compute_preview_dimensions(320, 240, 640), (320, 240));
}

#[cfg(windows)]
#[test]
fn milestone4_region_crop_and_smart_preview() {
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    use recnow_lib::win::capture::{CaptureTarget, WgcCapture};
    use recnow_lib::win::com::{ComMtaGuard, WinRtMtaGuard};
    use recnow_lib::win::d3d::{
        compute_physical_crop, BgraToNv12Processor, D3dContext, LogicalRegion,
    };
    use recnow_lib::win::encoder::{ContainerMode, EncoderConfig, MasterClock, MfVideoEncoder};
    use recnow_lib::win::enumerate::list_monitors;
    use recnow_lib::win::preview::PreviewSession;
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

    let crop = compute_physical_crop(
        &LogicalRegion {
            monitor_id: primary.id.clone(),
            x: 100.0,
            y: 80.0,
            width: 400.0,
            height: 225.0,
            scale_factor: primary.scale_factor,
        },
        primary.width,
        primary.height,
    );
    println!(
        "Region crop on {} ({}x{} @ {:.2}x): {:?}",
        primary.id, primary.width, primary.height, primary.scale_factor, crop
    );

    // 1) Smart Preview test (1.2s @ 10 FPS)
    #[derive(Default)]
    struct PreviewStats {
        count: usize,
        width: u32,
        height: u32,
        last_jpeg_len: usize,
        all_valid: bool,
    }
    let stats = Arc::new(Mutex::new(PreviewStats {
        all_valid: true,
        ..Default::default()
    }));
    let stats_cb = Arc::clone(&stats);

    let mut preview = PreviewSession::start_with_callback(
        CaptureTarget::Monitor(primary.hmonitor),
        Some(crop),
        true,
        move |frame| {
            let valid_jpeg = frame.jpeg.len() >= 4
                && frame.jpeg[0] == 0xFF
                && frame.jpeg[1] == 0xD8
                && frame.jpeg[frame.jpeg.len() - 2] == 0xFF
                && frame.jpeg[frame.jpeg.len() - 1] == 0xD9;
            let mut g = stats_cb.lock().unwrap();
            g.count += 1;
            g.width = frame.width;
            g.height = frame.height;
            g.last_jpeg_len = frame.jpeg.len();
            g.all_valid &= valid_jpeg;
        },
    );

    std::thread::sleep(Duration::from_millis(1200));
    preview.stop();
    assert!(!preview.is_running(), "Preview should be fully stopped");

    let count_at_stop = stats.lock().unwrap().count;
    std::thread::sleep(Duration::from_millis(250));
    let (count_after, pw, ph, last_jpeg_len, all_valid) = {
        let g = stats.lock().unwrap();
        (g.count, g.width, g.height, g.last_jpeg_len, g.all_valid)
    };
    println!(
        "Smart Preview: frames={} (after_stop={}), size={}x{}, last_jpeg={} bytes, all_valid={}",
        count_at_stop, count_after, pw, ph, last_jpeg_len, all_valid
    );
    assert!(count_at_stop >= 1, "Expected at least 1 preview frame");
    assert!(count_at_stop <= 14, "Preview exceeded 10 FPS throttle: {}", count_at_stop);
    assert_eq!(count_at_stop, count_after, "Preview emitted frames after stop()");
    assert!(pw <= 640, "Preview width exceeded 640px: {}", pw);
    assert!(all_valid, "Invalid JPEG header/footer detected");

    // 2) 2-second region-cropped recording
    let d3d = D3dContext::new().expect("D3dContext::new failed");
    let mut capture =
        WgcCapture::new_with_crop(&d3d, CaptureTarget::Monitor(primary.hmonitor), Some(crop), true)
            .expect("WgcCapture::new_with_crop failed");
    let (cw, ch) = capture.size();
    assert_eq!((cw, ch), (crop.width, crop.height));

    let out_path = std::env::temp_dir().join("recnow_m4_region.mp4");
    let mut encoder = MfVideoEncoder::new(
        &d3d,
        &EncoderConfig {
            output_path: out_path.clone(),
            width: cw,
            height: ch,
            fps: 30,
            bitrate: 4_000_000,
            container_mode: ContainerMode::Fmp4,
            allow_hardware: true,
            enable_audio: false,
        },
    )
    .expect("MfVideoEncoder::new failed");

    let nv12 = d3d.create_nv12_texture(cw, ch).expect("NV12 alloc failed");
    let vp = BgraToNv12Processor::new(&d3d, cw, ch, cw, ch).expect("VP init failed");

    capture.start().expect("capture start failed");
    let wait_start = Instant::now();
    while capture.latest_frame().is_none() && wait_start.elapsed() < Duration::from_secs(2) {
        std::thread::sleep(Duration::from_millis(5));
    }

    let clock = MasterClock::new();
    let dur_100ns = (10_000_000 / 30) as i64;
    let mut frames = 0u64;
    while clock.elapsed_active() < Duration::from_secs(2) {
        if let Some((bgra, _, _, _)) = capture.latest_frame() {
            vp.convert(&bgra, &nv12).expect("VP convert failed");
            encoder
                .write_nv12_texture(&d3d, &nv12, clock.pts_100ns(), dur_100ns)
                .expect("write failed");
            frames += 1;
        }
        std::thread::sleep(Duration::from_millis(33));
    }
    capture.stop();
    encoder.finalize().expect("finalize failed");

    let bytes = std::fs::read(&out_path).expect("read region mp4 failed");
    let has_ftyp = bytes.windows(4).any(|w| w == b"ftyp");
    let has_avc1 = bytes.windows(4).any(|w| w == b"avc1");
    println!(
        "Region Recording: {}x{}, frames={}, bytes={}, ftyp={}, avc1={}",
        cw, ch, frames, bytes.len(), has_ftyp, has_avc1
    );
    assert!(has_ftyp && has_avc1 && bytes.len() > 10_000);
    let _ = std::fs::remove_file(&out_path);
}
