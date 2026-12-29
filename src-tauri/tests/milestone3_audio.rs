#[cfg(windows)]
#[test]
fn milestone3_resampler_and_mixer_units() {
    use recnow_lib::win::audio::{
        mix_block_20ms, soft_limit, HermiteResampler, StereoRingBuffer, BLOCK_FRAMES_20MS,
        TARGET_SAMPLE_RATE,
    };

    // 1) Resample 44.1 kHz -> 48 kHz sine wave (0.1s = 4410 frames -> ~4800 frames).
    let mut rs44 = HermiteResampler::new(44_100, TARGET_SAMPLE_RATE);
    let src44: Vec<[f32; 2]> = (0..4_410)
        .map(|i| {
            let s = (2.0 * std::f32::consts::PI * 440.0 * i as f32 / 44_100.0).sin() * 0.5;
            [s, s]
        })
        .collect();
    let mut out44 = Vec::new();
    rs44.process(&src44, &mut out44);
    assert!(
        (out44.len() as i32 - 4_800).abs() < 16,
        "Expected ~4800 frames, got {}",
        out44.len()
    );
    assert!(out44.iter().all(|f| f[0].is_finite() && f[0].abs() <= 0.65));

    // 2) Resample 96 kHz -> 48 kHz (0.1s = 9600 frames -> ~4800 frames).
    let mut rs96 = HermiteResampler::new(96_000, TARGET_SAMPLE_RATE);
    let src96: Vec<[f32; 2]> = (0..9_600)
        .map(|i| {
            let s = (2.0 * std::f32::consts::PI * 1000.0 * i as f32 / 96_000.0).sin() * 0.4;
            [s, -s]
        })
        .collect();
    let mut out96 = Vec::new();
    rs96.process(&src96, &mut out96);
    assert!(
        (out96.len() as i32 - 4_800).abs() < 16,
        "Expected ~4800 frames, got {}",
        out96.len()
    );
    assert!(out96.iter().all(|f| f[0].is_finite() && f[0].abs() <= 0.55));

    // 3) Soft limiter never exceeds [-0.98, 0.98].
    assert!(soft_limit(5.0) <= 0.98);
    assert!(soft_limit(-5.0) >= -0.98);
    assert!((soft_limit(0.2) - 0.2).abs() < 1e-6);

    // 4) Silence padding when ring buffer has fewer than 960 frames.
    let mut ring = StereoRingBuffer::new(2048);
    ring.push(&[[0.5, -0.5]; 100]);
    let mut block = [[0.0f32; 2]; BLOCK_FRAMES_20MS];
    let popped = ring.pop_into(&mut block);
    assert_eq!(popped, 100);
    let mixed = mix_block_20ms(&block, &[], 1.0, 1.0);
    assert_eq!(mixed[200], 0);
    assert_eq!(mixed[201], 0);
}

#[cfg(windows)]
#[test]
fn milestone3_av_record_with_pause() {
    use std::path::PathBuf;
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    use recnow_lib::win::audio::{AudioCaptureEngine, BLOCK_FRAMES_20MS, TARGET_SAMPLE_RATE};
    use recnow_lib::win::capture::{CaptureTarget, WgcCapture};
    use recnow_lib::win::com::{ComMtaGuard, WinRtMtaGuard};
    use recnow_lib::win::d3d::{BgraToNv12Processor, D3dContext};
    use recnow_lib::win::encoder::{
        compute_output_dimensions, ContainerMode, EncoderConfig, MasterClock, MfVideoEncoder,
        QualityPreset,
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

    let d3d = D3dContext::new().expect("D3dContext::new failed");
    let mut capture = WgcCapture::new(&d3d, CaptureTarget::Monitor(primary.hmonitor), true)
        .expect("WgcCapture::new failed");
    let (src_w, src_h) = capture.size();
    let preset = QualityPreset::Balanced;
    let (out_w, out_h) = compute_output_dimensions(src_w, src_h, preset);
    let fps = preset.fps();

    let user_profile = std::env::var("USERPROFILE").expect("USERPROFILE missing");
    let out_path = PathBuf::from(user_profile)
        .join("Videos")
        .join("RecNow")
        .join("milestone3_av_test.mp4");

    let encoder = MfVideoEncoder::new(
        &d3d,
        &EncoderConfig {
            output_path: out_path.clone(),
            width: out_w,
            height: out_h,
            fps,
            bitrate: preset.bitrate(),
            container_mode: ContainerMode::Fmp4,
            allow_hardware: true,
            enable_audio: true,
        },
    )
    .expect("MfVideoEncoder::new with AAC failed");

    let backend = encoder.backend;
    let container = encoder.container;
    let encoder = Arc::new(Mutex::new(encoder));

    let mut nv12_ring = Vec::with_capacity(4);
    for _ in 0..4 {
        nv12_ring.push(d3d.create_nv12_texture(out_w, out_h).expect("NV12 alloc failed"));
    }
    let mut vp = BgraToNv12Processor::new(&d3d, src_w, src_h, out_w, out_h)
        .expect("BgraToNv12Processor failed");

    capture.start().expect("capture start failed");
    let wait_start = Instant::now();
    while capture.latest_frame().is_none() && wait_start.elapsed() < Duration::from_secs(2) {
        std::thread::sleep(Duration::from_millis(5));
    }

    let mut audio = AudioCaptureEngine::start(true, true, None);
    let clock = Arc::new(Mutex::new(MasterClock::new()));

    // Target: 8s active recording with a 2s pause at t=3s.
    let target_active = Duration::from_secs(8);
    let frame_interval = Duration::from_nanos(1_000_000_000 / fps as u64);
    let video_dur_100ns = (10_000_000 / fps) as i64;
    let audio_dur_100ns: i64 = 200_000; // 20 ms in 100 ns units
    let audio_interval = Duration::from_millis(20);

    let mut next_video = Instant::now();
    let mut next_audio = Instant::now();
    let mut video_frames: u64 = 0;
    let mut audio_blocks: u64 = 0;
    let mut did_pause = false;

    loop {
        let elapsed_active = clock.lock().unwrap().elapsed_active();
        if elapsed_active >= target_active {
            break;
        }

        // Pause for 2 seconds at active t >= 3s.
        if !did_pause && elapsed_active >= Duration::from_secs(3) {
            did_pause = true;
            println!("  [pause] pausing for 2.0s at active={:.2}s", elapsed_active.as_secs_f64());
            clock.lock().unwrap().pause();
            std::thread::sleep(Duration::from_secs(2));
            audio.drain_buffers();
            clock.lock().unwrap().resume();
            let now = Instant::now();
            next_video = now;
            next_audio = now;
            println!("  [resume] resumed cleanly");
        }

        let now = Instant::now();
        if now >= next_video {
            if let Some((bgra_tex, fw, fh, _)) = capture.latest_frame() {
                if vp.in_size != (fw, fh) {
                    vp = BgraToNv12Processor::new(&d3d, fw, fh, out_w, out_h)
                        .expect("VP resize failed");
                }
                let nv12_tex = &nv12_ring[(video_frames as usize) % nv12_ring.len()];
                vp.convert(&bgra_tex, nv12_tex).expect("VP convert failed");
                let pts = clock.lock().unwrap().pts_100ns();
                encoder
                    .lock()
                    .unwrap()
                    .write_nv12_texture(&d3d, nv12_tex, pts, video_dur_100ns)
                    .expect("write_nv12_texture failed");
                video_frames += 1;
            }
            next_video += frame_interval;
            if next_video < now {
                next_video = now;
            }
        }

        if now >= next_audio {
            let pcm = audio.pop_mixed_20ms_i16(1.0, 1.0);
            let pts_100ns = (audio_blocks as i64 * BLOCK_FRAMES_20MS as i64 * 10_000_000)
                / TARGET_SAMPLE_RATE as i64;
            let clock_pts = clock.lock().unwrap().pts_100ns();
            // Drift resync if > 40 ms behind clock (400_000 * 100ns).
            let effective_pts = if (clock_pts - pts_100ns).abs() > 400_000 {
                clock_pts
            } else {
                pts_100ns
            };
            encoder
                .lock()
                .unwrap()
                .write_audio_pcm_i16(&pcm, effective_pts, audio_dur_100ns)
                .expect("write_audio_pcm_i16 failed");
            audio_blocks += 1;
            next_audio += audio_interval;
            if next_audio < now {
                next_audio = now;
            }
        }

        std::thread::sleep(Duration::from_millis(2));
    }

    let levels = audio.levels();
    audio.stop();
    capture.stop();

    let encoder = Arc::try_unwrap(encoder)
        .ok()
        .expect("encoder still shared")
        .into_inner()
        .unwrap();
    encoder.finalize().expect("encoder finalize failed");

    let video_dur_s = video_frames as f64 / fps as f64;
    let audio_dur_s = (audio_blocks as f64 * BLOCK_FRAMES_20MS as f64) / TARGET_SAMPLE_RATE as f64;
    let delta_ms = (video_dur_s - audio_dur_s).abs() * 1000.0;

    let bytes = std::fs::read(&out_path).expect("failed to read output mp4");
    let has_ftyp = bytes.windows(4).any(|w| w == b"ftyp");
    let has_moof = bytes.windows(4).any(|w| w == b"moof");
    let has_avc1 = bytes.windows(4).any(|w| w == b"avc1");
    let has_mp4a = bytes.windows(4).any(|w| w == b"mp4a");

    println!("=== MILESTONE 3 A/V REPORT ===");
    println!("  path:         {}", out_path.display());
    println!("  backend:      {:?} / {:?}", backend, container);
    println!("  video:        {} frames ({:.3}s) @ {}x{} {}fps", video_frames, video_dur_s, out_w, out_h, fps);
    println!("  audio:        {} blocks ({:.3}s) @ 48kHz stereo AAC 192kbps", audio_blocks, audio_dur_s);
    println!("  av_delta:     {:.1} ms", delta_ms);
    println!("  meters:       sys=({:.3}/{:.3}, disc={}) mic=({:.3}/{:.3}, disc={})",
        levels.system_rms, levels.system_peak, levels.system_disconnected,
        levels.mic_rms, levels.mic_peak, levels.mic_disconnected);
    println!("  file_size:    {} bytes ({:.2} MB)", bytes.len(), bytes.len() as f64 / 1_048_576.0);
    println!("  boxes:        ftyp={} moof={} avc1={} mp4a={}", has_ftyp, has_moof, has_avc1, has_mp4a);

    assert!(has_ftyp && has_avc1 && has_mp4a, "Missing expected MP4/H.264/AAC boxes");
    assert!(delta_ms < 100.0, "A/V duration drift too high: {:.1} ms", delta_ms);
}
