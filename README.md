<div align="center">
  <img src="assets/logo.svg" alt="RecNow Logo" width="76" height="76" />
  <h1>RecNow</h1>
  <p><strong>Lightweight native Windows screen recorder built with Tauri v2, Rust, Direct3D 11, WASAPI, and Media Foundation.</strong></p>
  <p>
    <img src="https://img.shields.io/badge/platform-Windows%2010%2F11%20x64-0078D6?style=flat-square&logo=windows&logoColor=white" alt="Windows 10/11 x64" />
    <img src="https://img.shields.io/badge/Tauri-v2-24C8DB?style=flat-square&logo=tauri&logoColor=white" alt="Tauri v2" />
    <img src="https://img.shields.io/badge/Rust-1.78%2B-DEA584?style=flat-square&logo=rust&logoColor=black" alt="Rust" />
    <img src="https://img.shields.io/badge/UI-React%20%2B%20Tailwind%20v4-38BDF8?style=flat-square&logo=tailwindcss&logoColor=white" alt="React + Tailwind CSS v4" />
    <img src="https://img.shields.io/badge/license-MIT-30A46C?style=flat-square" alt="MIT License" />
  </p>
</div>

<p align="center">
  <img src="assets/preview.png" alt="RecNow App Preview" width="760" />
</p>

---

## Key Features

- **3 Capture Modes:** Full Screen (multi-monitor), Window (with instant closed-window detection), and Region (single monitor, HiDPI-aware GPU crop).
- **Smart Preview:** Live preview capped at `640 px` and `10 FPS` while idle. Automatically stops when recording starts to keep CPU and GPU usage minimal.
- **Internal Audio + Microphone:** Digital **WASAPI Loopback** plus optional microphone capture, 4-point Hermite resampling to `48 kHz` stereo, 20 ms mixer with silence padding, soft limiter, and live level meters. No virtual audio cables required.
- **Zero-Copy Hardware Encoding:** Direct3D 11 `BGRA -> NV12` conversion (`ID3D11VideoProcessor`) fed into Windows Media Foundation H.264/AAC `192 kbps` (Intel QuickSync, NVIDIA NVENC, or AMD AMF), with automatic software H.264 fallback if hardware initialization fails.
- **Crash-Safe Output:** Writes **Fragmented MP4 (`fMP4`)** by default so recordings remain readable up to the last flushed fragment even if the process terminates unexpectedly.
- **Low-Overhead Controls:** Dark DWM window chrome, draggable mini floating bar excluded from capture (`WDA_EXCLUDEFROMCAPTURE`), system tray menu, and customizable global hotkeys (`Ctrl+Alt+R` Start/Stop, `Ctrl+Alt+P` Pause/Resume).

## Quality Presets

| Preset | Resolution Cap | Frame Rate | Video Bitrate |
| :--- | :--- | :--- | :--- |
| **Light** | `1280 x 720` | `30 fps` | `4 Mbps` |
| **Balanced** *(default)* | `1920 x 1080` | `30 fps` | `8 Mbps` |
| **High** | Native (even) | `60 fps` | `18 Mbps` |
| **Custom** | `320x240` to `3840x2160` | `15` to `60 fps` | `2` to `30 Mbps` |

All presets preserve aspect ratio, round dimensions down to even values, and never upscale smaller sources.

## Tech Stack

| Layer | Technology |
| :--- | :--- |
| App Shell | Tauri v2 (system WebView2 Runtime) |
| Frontend | React 19, TypeScript, Tailwind CSS v4, Vite |
| Screen Capture | `Windows.Graphics.Capture` (WGC) |
| GPU Processing | Direct3D 11 (`CopySubresourceRegion`, `ID3D11VideoProcessor`) |
| Audio Pipeline | WASAPI Loopback + Capture, custom Rust Hermite resampler |
| Encoding & Muxing | Windows Media Foundation (`IMFSinkWriter`, H.264 + AAC) |

## System Requirements

- **OS:** Windows 10 version **2004 (Build 19041)** or newer, or Windows 11 (64-bit).
- **Runtime:** Microsoft Edge WebView2 Runtime (installed automatically by the bootstrapper if missing).

## Known OS Behavior

- **Windows 10 Capture Border:** Windows 10 renders a thin system yellow border around the captured monitor or window. Hiding the capture border is supported only on Windows 11.
- **Windows SmartScreen:** Unsigned portfolio releases may trigger a SmartScreen warning on first install. Select **More info -> Run anyway** to proceed.

## Output, Config & Logs

- **Recordings:** `%USERPROFILE%\Videos\RecNow\RecNow_YYYY-MM-DD_HH-mm-ss.mp4`
- **Configuration:** `%APPDATA%\cv.rafanuf.recnow\config.json`
- **Log file:** `%APPDATA%\cv.rafanuf.recnow\recnow.log`

## Building from Source (Windows)

Prerequisites:
- Rust (`stable-x86_64-pc-windows-msvc`)
- Visual Studio C++ Build Tools and Windows 10/11 SDK
- Node.js LTS

```powershell
$env:CARGO_BUILD_JOBS = "4"
npm install
npm run tauri dev      # Development mode
npm run tauri build    # Production NSIS installer
```

Installer output:
`src-tauri/target/release/bundle/nsis/RecNow_1.0.0_x64-setup.exe`

## License

MIT
