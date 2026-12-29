#[cfg(windows)]
#[test]
fn milestone1_probe() {
    use recnow_lib::win::com::{ComMtaGuard, WinRtMtaGuard};
    use recnow_lib::win::d3d::{BgraToNv12Processor, CropRect, D3dContext};
    use recnow_lib::win::enumerate::{list_audio_inputs, list_monitors, list_windows};
    use recnow_lib::win::window_ext::{apply_dark_titlebar, exclude_from_capture};
    use windows::Win32::UI::HiDpi::{
        SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
    };

    // Best-effort per-monitor DPI awareness v2 so Retina scaling reports accurately.
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }

    let _com = ComMtaGuard::new().expect("ComMtaGuard::new failed");
    println!("COM MTA initialized OK");

    let _winrt = WinRtMtaGuard::new().expect("WinRtMtaGuard::new failed");
    println!("WinRT MTA initialized OK");

    let monitors = list_monitors().expect("list_monitors failed");
    println!("\n=== MONITORS ({}) ===", monitors.len());
    for m in &monitors {
        println!(
            "  [{}] {} | {}x{} @ ({}, {}) | scale={:.2}x | primary={} | hmonitor=0x{:X}",
            m.id, m.name, m.width, m.height, m.x, m.y, m.scale_factor, m.is_primary, m.hmonitor
        );
    }
    assert!(!monitors.is_empty(), "Expected at least 1 monitor");

    let windows_list = list_windows().expect("list_windows failed");
    println!("\n=== WINDOWS ({}) ===", windows_list.len());
    for w in windows_list.iter().take(15) {
        println!(
            "  hwnd=0x{:X} | pid={} | min={} | {}",
            w.hwnd, w.process_id, w.is_minimized, w.title
        );
    }
    if windows_list.len() > 15 {
        println!("  ... ({} more)", windows_list.len() - 15);
    }

    let mics = list_audio_inputs().expect("list_audio_inputs failed");
    println!("\n=== AUDIO INPUTS ({}) ===", mics.len());
    for d in &mics {
        println!("  default={} | {} | id={}", d.is_default, d.name, d.id);
    }

    println!("\n=== D3D11 CORE ===");
    let d3d = D3dContext::new().expect("D3dContext::new failed");
    println!(
        "  D3D11 device OK | feature_level=0x{:X} | reset_token={}",
        d3d.feature_level.0, d3d.reset_token
    );

    let src = d3d
        .create_bgra_texture(640, 360)
        .expect("create_bgra_texture(640x360) failed");
    let cropped = d3d
        .create_bgra_texture(320, 180)
        .expect("create_bgra_texture(320x180) failed");
    d3d.copy_subresource_region(
        &src,
        &cropped,
        CropRect {
            x: 160,
            y: 90,
            width: 320,
            height: 180,
        },
    );
    println!("  CopySubresourceRegion 640x360 -> 320x180 OK");

    let nv12 = d3d
        .create_nv12_texture(160, 90)
        .expect("create_nv12_texture(160x90) failed");
    let vp = BgraToNv12Processor::new(&d3d, 320, 180, 160, 90)
        .expect("BgraToNv12Processor::new failed");
    vp.convert(&cropped, &nv12)
        .expect("BgraToNv12Processor::convert failed");
    println!("  ID3D11VideoProcessor BGRA 320x180 -> NV12 160x90 OK");

    assert!(
        apply_dark_titlebar(0).is_err(),
        "Expected invalid HWND error for apply_dark_titlebar(0)"
    );
    assert!(
        exclude_from_capture(0).is_err(),
        "Expected invalid HWND error for exclude_from_capture(0)"
    );
    println!("  window_ext invalid-HWND checks OK");
}
