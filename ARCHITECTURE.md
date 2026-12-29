# ARCHITECTURE — RecNow v1.0.0

## 1. Pilihan Teknologi
* **App Shell & UI:** Tauri v2 + React + TypeScript + Tailwind CSS (ukuran kecil, memakai WebView2 OS).
* **Core Backend (Native Windows):** Rust + **satu crate `windows` tunggal** untuk seluruh API Windows:
  * Screen Capture: `Windows.Graphics.Capture` (WGC)
  * GPU & Crop & Preview Downscale: `Direct3D 11` (`ID3D11Device`, `CopySubresourceRegion`, `ID3D11VideoProcessor`)
  * Audio Capture: `WASAPI` (Loopback + Microphone)
  * Video/Audio Encode & Mux: `Windows Media Foundation` (`IMFSinkWriter` + `IMFDXGIDeviceManager`)
* **Alasan tidak memakai `windows-capture` / FFmpeg sidecar:**
  * Menghindari konflik versi internal crate `windows`.
  * Tidak membundel binary FFmpeg (+60–80 MB) agar installer tetap ringan.
  * Kontrol penuh atas *zero-copy* D3D11 → QuickSync/NVENC/AMF dan `fMP4`.

## 2. Struktur Direktori
```text
recnow/
├── src/                          # React + TypeScript UI
│   ├── components/
│   │   ├── PreviewBox.tsx        # <canvas> penerima raw JPEG bytes
│   │   ├── AudioMeters.tsx       # Meter level system & mic
│   │   ├── RegionOverlay.tsx     # Overlay seleksi region transparan
│   │   ├── FloatingBar.tsx       # Mini control bar saat recording
│   │   └── FinishedCard.tsx      # Aksi Play / Open Folder / Copy / Delete
│   ├── lib/
│   │   ├── ipc.ts                # Typed invoke & Channel wrapper
│   │   └── types.ts              # Mirror struct config & state Rust
│   ├── App.tsx                   # Router ringan berbasis window label
│   └── main.tsx
├── src-tauri/
│   ├── Cargo.toml
│   ├── tauri.conf.json
│   ├── capabilities/
│   │   └── default.json          # Izin window, dialog, hotkey, opener
│   └── src/
│       ├── main.rs               # Entry point desktop
│       ├── lib.rs                # Setup Tauri, tray, hotkeys, DWM dark mode
│       ├── config.rs             # Load/save JSON %APPDATA%
│       ├── state.rs              # State machine & shared Arc<Mutex/Atomic>
│       ├── logging.rs            # File logger %APPDATA%\cv.rafanuf.recnow\recnow.log
│       ├── win/
│       │   ├── com.rs            # Guard RAII CoInitializeEx / RoInitialize
│       │   ├── enumerate.rs      # Monitor, Window, & Audio Device list
│       │   ├── d3d.rs            # D3D11 device, IMFDXGIDeviceManager, crop & NV12
│       │   ├── capture.rs        # WGC session + frame arrival handler
│       │   ├── preview.rs        # Downscale max 640px + JPEG encode @ 10 FPS
│       │   ├── audio.rs          # WASAPI loopback/mic + Hermite resampler + 20ms mixer
│       │   ├── encoder.rs        # Media Foundation SinkWriter (H.264/AAC, fMP4)
│       │   └── window_ext.rs     # WDA_EXCLUDEFROMCAPTURE & DWM dark titlebar
│       ├── recorder.rs           # Orkestrator start/pause/resume/stop/finalize
│       └── commands.rs           # Tauri #[command] endpoints
├── PRD.md
├── ARCHITECTURE.md
├── DESIGN.md
├── AGENT_PLAN.md
└── README.md
```

## 3. Model Threading & COM Apartments (Wajib Patuh)
| Thread | Apartment | Tugas |
| :--- | :--- | :--- |
| Main / UI Thread (Tauri) | `STA` (managed WebView2) | Event window, tray, hotkey, IPC command dispatch |
| Capture Thread (Video) | `MTA` (`RoInitialize`) | Inisialisasi D3D11, sesi WGC, crop GPU, konversi `NV12`, kirim frame ke encoder atau preview |
| Loopback Thread | `MTA` (`CoInitializeEx`) | Baca paket `WASAPI Loopback`, resample ke 48 kHz stereo, push ke ring buffer |
| Mic Thread | `MTA` (`CoInitializeEx`) | Baca paket `WASAPI Capture`, resample ke 48 kHz stereo, push ke ring buffer |
| Audio Mixer / Writer Thread | `MTA` (`CoInitializeEx`) | Tick presisi tiap 20 ms (`960` frame), silence padding, gain + soft limiter, encode & tulis sample audio |
| Video Writer Thread | `MTA` (`CoInitializeEx`) | Terima `ID3D11Texture2D` (bounded queue kapasitas 3 frame), panggil `IMFSinkWriter::WriteSample` |

> Aturan wajib: setiap worker thread memanggil guard RAII COM/WinRT sendiri; tidak ada `IMFSinkWriter` atau objek D3D11 yang diakses tanpa proteksi `ID3D11Multithread::SetMultithreadProtected(true)` dan `Mutex` serialisasi `WriteSample`.

## 4. Pipeline Video Zero-Copy & Region Capture
1. **Koordinat Region:** Overlay menampilkan dimensi *logical px*, lalu saat dilepas UI mengirim `{ monitor_id, x, y, width, height, scale_factor }`.
2. **Konversi DPI & Clamping di Backend:**
   * `phys_x = round(x * scale_factor)` (di-clamp dalam batas monitor)
   * `phys_w = floor(width * scale_factor) & !1` (genap, minimal `64`)
   * `phys_h = floor(height * scale_factor) & !1` (genap, minimal `64`)
3. **Crop di GPU:** `ID3D11DeviceContext::CopySubresourceRegion` menyalin rect `(phys_x, phys_y, phys_x + phys_w, phys_y + phys_h)` ke `crop_tex` (`B8G8R8A8_UNORM`).
4. **Scaling & Konversi Warna:**
   * Saat `Idle` (*Smart Preview*): `ID3D11VideoProcessor` downscale `crop_tex` ke lebar maks. 640 px, throttle 100 ms (10 FPS), map staging texture hanya untuk frame preview kecil ini, encode JPEG (`jpeg-encoder`, kualitas ~72), kirim raw bytes melalui **Tauri `Channel<Vec<u8>>`**. Frontend merender via `createImageBitmap` dan wajib memanggil `prevBitmap.close()`.
   * Saat `Recording`: jalur preview dimatikan total. `crop_tex` dikirim melalui `ID3D11VideoProcessor` (skala sesuai preset tanpa *upscale* + konversi `BGRA → NV12`) langsung ke sample Media Foundation (`MFCreateDXGISurfaceBuffer`).

## 5. Encoder & Fallback Pipeline
* **SinkWriter Attributes:**
  * `MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS = true`
  * `MF_SINK_WRITER_DISABLE_THROTTLING = true`
  * `MF_SINK_WRITER_D3D_MANAGER = dxgi_device_manager`
  * `MF_TRANSCODE_CONTAINERTYPE = MFTranscodeContainerType_FMPEG4` (fallback `MFTranscodeContainerType_MPEG4` jika init gagal atau user mematikan `fmp4` di config)
* **Format Video Output:** `MFVideoFormat_H264` (Baseline/Main/High sesuai MFT, YUV `NV12`, bitrate CBR/VBR dari preset, keyframe interval `2 * fps`).
* **Format Video Input:** `MFVideoFormat_NV12` (ukuran output genap).
* **Fallback Otomatis:** Bila inisialisasi Hardware MFT gagal (misal driver Intel Boot Camp lama atau resource penuh), lepas `D3D_MANAGER` dan buat ulang `IMFSinkWriter` dengan Software H.264 MFT bawaan Windows (catat di `recnow.log` dan kirim peringatan ringan ke UI).

## 6. Pipeline Audio (Bebas Drift & Anti-Clipping)
1. Baca format mix asli perangkat (`GetMixFormat`, umumnya `f32` 44.1/48/96 kHz, 1–2 ch; dukung juga `i16`).
2. Normalisasi channel ke stereo (`mono → L=R=x`, `>2 ch → ambil front L/R`).
3. Jika `device_rate != 48_000`, jalankan **4-point Hermite cubic resampler** murni Rust ke `48_000 Hz`.
4. Setiap `20 ms` (`960` sample stereo), Audio Mixer Thread menarik `960` sample dari ring buffer Loopback dan Mic:
   * Bila buffer kurang (misal Windows hening atau perangkat terputus), sisa diisi `0.0` (*silence padding*) dan flag peringatan perangkat aktif.
   * Penjumlahan: `mix = loopback_s * loopback_gain + mic_s * mic_gain`.
   * *Soft limiter*: `if mix.abs() > 0.85 { mix.tanh() * 0.98 } else { mix }` (clamp akhir `[-0.98, 0.98]`).
   * Konversi ke `i16` interleaved PCM → `IMFSinkWriter::WriteSample` ke stream **AAC 48 kHz Stereo, 192 kbps (`24_000 B/s`)**.
5. Audio meter dikirim ke UI maksimal **20 FPS** (RMS & peak `0.0..1.0`) hanya saat state `Idle` atau jika UI sedang terlihat.

## 7. Sinkronisasi Waktu (Master Clock & Pause)
* Referensi waktu tunggal: `std::time::Instant` (`QueryPerformanceCounter` di Windows) saat rekaman mulai (`t0`).
* Satuan stempel waktu Media Foundation: **100 nanoseconds** (`1 s = 10_000_000` ticks).
* Saat `Pause`: catat `pause_start = Instant::now()`.
* Saat `Resume`: `paused_total += Instant::now() - pause_start`.
* Rumus PTS setiap sample video maupun audio:
  ```text
  pts_100ns = ((Instant::now() - t0) - paused_total).as_nanos() / 100
  ```
* Sample audio dihitung kontinu berdasarkan jumlah frame tertulis (`total_audio_frames * 10_000_000 / 48_000`) dan disinkronkan ulang bila menyimpang lebih dari 40 ms dari `pts_100ns` clock (menyisipkan/membuang silence frame).
* **Video Frame Rate Pacing:** WGC bersifat event-driven (hanya kirim frame saat layar berubah). Video Writer Thread tetap mengirim frame terbaru (*frame duplication*) atau menetapkan durasi sample sesuai `10_000_000 / target_fps` sehingga video tetap mulus ketika layar statis dan tidak mempercepat durasi saat halaman diam.

## 8. Skema State Machine
`Idle` ⇄ `SelectingRegion` → `Countdown` → `Recording` ⇄ `Paused` → `Finalizing` → `Finished` → `Idle`

* Transisi `Recording → Finalizing` dipicu oleh: klik **Stop**, hotkey `Ctrl+Alt+R`, penutupan jendela sumber (mode Window), atau error fatal encoder.
* Pada `Finalizing`: hentikan thread capture → tunggu mixer drain maksimal 300 ms → panggil `IMFSinkWriter::Finalize()` → hapus *floating bar* → tampilkan jendela utama pada state `Finished`.

## 9. Skema Konfigurasi (`%APPDATA%\cv.rafanuf.recnow\config.json`)
```json
{
  "version": 1,
  "output_dir": "",
  "preset": "balanced",
  "show_cursor": true,
  "countdown_sec": 3,
  "close_to_tray": false,
  "container_mode": "fmp4",
  "source": {
    "mode": "screen",
    "monitor_id": null,
    "window_hwnd": null,
    "last_region": null
  },
  "audio": {
    "system_enabled": true,
    "system_gain": 1.0,
    "mic_enabled": false,
    "mic_device_id": null,
    "mic_gain": 1.0
  },
  "hotkeys": {
    "toggle_record": "Ctrl+Alt+R",
    "toggle_pause": "Ctrl+Alt+P"
  }
}
```