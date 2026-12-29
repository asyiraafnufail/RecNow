#[test]
fn milestone5_config_and_state_machine() {
    use recnow_lib::config::{
        container_enum, effective_output_dir, generate_output_file, preset_enum,
        resolve_video_params, AppConfig,
    };
    use recnow_lib::logging::{init_logging, log_file_path};
    use recnow_lib::state::{AppState, RecorderPhase};
    use recnow_lib::win::encoder::{ContainerMode, QualityPreset};

    // 1) Config defaults & JSON round-trip
    let cfg = AppConfig::default();
    assert_eq!(cfg.version, 1);
    assert_eq!(cfg.preset, "balanced");
    assert_eq!(cfg.countdown_sec, 3);
    assert_eq!(cfg.container_mode, "fmp4");
    assert_eq!(cfg.hotkeys.toggle_record, "Ctrl+Alt+R");
    assert_eq!(cfg.hotkeys.toggle_pause, "Ctrl+Alt+P");
    assert_eq!(preset_enum(&cfg), QualityPreset::Balanced);
    assert_eq!(container_enum(&cfg), ContainerMode::Fmp4);

    let json = serde_json::to_string(&cfg).expect("serialize failed");
    let decoded: AppConfig = serde_json::from_str(&json).expect("deserialize failed");
    assert_eq!(decoded.source.mode, "screen");
    assert!(decoded.audio.system_enabled);

    // 2) Output path generation
    let dir = effective_output_dir(&cfg);
    assert!(dir.to_string_lossy().contains("RecNow"));
    let file = generate_output_file(&cfg);
    let fname = file.file_name().unwrap().to_string_lossy();
    assert!(fname.starts_with("RecNow_") && fname.ends_with(".mp4"));

    // 3) State machine & is_busy rules
    let state = AppState::new();
    assert_eq!(state.phase(), RecorderPhase::Idle);
    assert!(!state.is_busy());

    state.set_phase(RecorderPhase::Countdown);
    assert!(state.is_busy());

    state.set_phase(RecorderPhase::Recording);
    assert!(state.is_busy());

    state.set_phase(RecorderPhase::Paused);
    assert!(state.is_busy());

    state.set_phase(RecorderPhase::Finalizing);
    assert!(state.is_busy());

    state.set_phase(RecorderPhase::Finished);
    assert!(!state.is_busy());

    let snap = state.snapshot();
    let snap_json = serde_json::to_string(&snap).expect("snapshot serialize failed");
    assert!(snap_json.contains("\"finished\""));

    // 4) Custom resolution / FPS / bitrate resolution
    let custom_cfg = AppConfig {
        preset: "custom".to_string(),
        custom_quality: recnow_lib::config::CustomQualityConfig {
            width: 1600,
            height: 900,
            fps: 48,
            bitrate_mbps: 12,
        },
        ..Default::default()
    };
    let (cw, ch, cfps, cbr) = resolve_video_params(&custom_cfg, 2560, 1600);
    assert_eq!((cw, ch, cfps, cbr), (1440, 900, 48, 12_000_000));

    // 5) Logging setup creates recnow.log
    init_logging();
    let log_path = log_file_path();
    assert!(log_path.exists(), "Expected recnow.log at {:?}", log_path);
}
