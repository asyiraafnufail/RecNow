# RecNow

Ultra-lightweight, native Windows screen recorder built with **Tauri v2**, **Rust**, **Direct3D 11**, **Windows.Graphics.Capture**, **WASAPI Loopback**, and **Windows Media Foundation**.

## Features (v1.0.0)
* **3 Capture Modes:** Full Screen (multi-monitor), Window, and Region (single monitor, HiDPI-aware GPU crop).
* **Smart Preview:** Lightweight live preview (max 640 px @ 10 FPS) before recording; automatically disabled while recording to keep CPU/GPU usage minimal.
* **Crystal-Clear Internal Audio:** Digital **WASAPI Loopback** + optional Microphone with 48 kHz stereo Hermite resampling, silence padding, and soft limiter — no virtual audio cable needed.
* **Hardware Encoding:** Zero-copy D3D11 → H.264/AAC (`.mp4`, Fragmented MP4) via Intel QuickSync, NVIDIA NVENC, or AMD AMF, with automatic software fallback.
* **Minimal Native Controls:** Dark DWM window chrome, *always-on-top* mini floating bar excluded from capture (`WDA_EXCLUDEFROMCAPTURE`), system tray controls, and customizable global hotkeys (`Ctrl+Alt+R` Start/Stop, `Ctrl+Alt+P` Pause/Resume).
* **Tiny Footprint:** NSIS installer (`RecNow_1.0.0_x64-setup.exe`) using the system WebView2 Runtime.

## System Requirements
* Windows 10 version **2004 (Build 19041)** or newer, or Windows 11 (64-bit).
* Microsoft Edge WebView2 Runtime (installed automatically by the bootstrapper if missing).

## Known Behavior
* **Windows 10 Yellow Capture Border:** Windows 10 displays a system yellow border around the captured monitor/window (on Region mode, around the source monitor). Hiding the capture border is only supported by Windows 11.
* **Windows SmartScreen:** Early public/portfolio releases are unsigned. Click **More info → Run anyway** on the first launch if SmartScreen prompts.

## Output & Config Locations
* Recordings: `%USERPROFILE%\Videos\RecNow\RecNow_YYYY-MM-DD_HH-mm-ss.mp4`
* Configuration: `%APPDATA%\cv.rafanuf.recnow\config.json`
* Log file: `%APPDATA%\cv.rafanuf.recnow\recnow.log`

## Build from Source (Windows)
Prerequisites: Rust (`x86_64-pc-windows-msvc`), Visual Studio C++ Build Tools, Windows SDK, Node.js LTS.

```powershell
$env:CARGO_BUILD_JOBS="4"
npm install
npm run tauri dev      # Development
npm run tauri build    # Production NSIS installer
```

Output installer:
`src-tauri/target/release/bundle/nsis/RecNow_1.0.0_x64-setup.exe`

## License
MIT (or private/portfolio license before public release).