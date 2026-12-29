# PRD — RecNow v1.0.0

## 1. Ringkasan Produk
**RecNow** adalah aplikasi perekam layar desktop khusus Windows yang ultra-ringan, cepat dijalankan, dan menghasilkan rekaman video dengan audio internal jernih tanpa driver virtual tambahan.

* **Pengembang:** Asyiraaf Nufail (`rafanuf.cv`)
* **Target OS:** Windows 10 versi 2004 (Build 19041+) & Windows 11, 64-bit (`x86_64`)
* **Bundle Identifier:** `cv.rafanuf.recnow`
* **Artifact Rilis:** `RecNow_1.0.0_x64-setup.exe` (NSIS, unsigned untuk rilis gratis/portofolio)
* **Bahasa Antarmuka (UI):** English

## 2. Prinsip Desain Non-Negosiasi
1. **Ringan:** Ukuran installer target di bawah 15 MB (menggunakan runtime WebView2 bawaan OS via bootstrapper); pemakaian CPU rendah lewat *hardware encoding* GPU *zero-copy*; tanpa *live preview* saat merekam.
2. **Native Feel:** Menggunakan API native Windows (WGC, D3D11, WASAPI, Media Foundation), *native dark titlebar*, *system tray* standar, serta dukungan penuh HiDPI / multi-monitor scaling.
3. **Andal ("Just Works"):** Rekaman aman dari *crash* lewat container Fragmented MP4, audio tetap sinkron saat hening maupun saat *pause/resume*, dan *fallback* otomatis ke software encoder bila hardware encoder tidak tersedia.

## 3. Ruang Lingkup Fitur MVP (v1.0.0)

### 3.1 Pemilihan Sumber & Smart Preview
* **Full Screen:** Mendukung pemilihan monitor tertentu pada setup multi-monitor.
* **Window:** Menangkap satu jendela aplikasi aktif yang dipilih dari daftar.
* **Region:** Memilih area persegi bebas dalam **satu monitor** lewat overlay transparan dengan *crosshair*, indikator ukuran real-time (`W × H`), tombol batal (`Esc`), tombol **Change Region**, dan penyimpanan koordinat terakhir.
* **Smart Preview:** Preview aktif saat state `Idle` (lebar maks. 640 px @ 10 FPS). Preview **berhenti otomatis** begitu rekaman dimulai.

### 3.2 Audio & Monitoring
* **System Audio (Internal):** Toggle terpisah menggunakan **WASAPI Loopback** (digital murni, tanpa kabel virtual).
* **Microphone:** Toggle terpisah dengan *dropdown* pemilih perangkat input dan *volume slider* (0%–150%).
* **Audio Level Meter:** Indikator bar real-time di GUI untuk System Audio dan Microphone saat `Idle` agar user dapat memastikan suara masuk sebelum merekam.
* **Kualitas Standar:** Seluruh stream di-*resample* ke **48 kHz Stereo**, diproteksi *soft limiter*, dan di-encode ke **AAC 192 kbps**.

### 3.3 Perekaman & Kontrol
* **Countdown Opsional:** Default **3 detik** (opsi: `Off` / `3s`).
* **Kontrol State:** `Start`, `Pause`, `Resume`, dan `Stop` melalui *mini floating bar* atau *system tray*.
* **Mini Floating Bar:** Selalu di atas (*always-on-top*), berukuran kompak, dan **disembunyikan dari hasil rekaman** menggunakan `WDA_EXCLUDEFROMCAPTURE`.
* **Global Hotkey (kustomisasi lokal):**
  * Start / Stop: `Ctrl+Alt+R`
  * Pause / Resume: `Ctrl+Alt+P`
* **Opsi Kursor:** Toggle *Show Mouse Cursor*.

### 3.4 Output & Aksi Pasca-Rekaman
* **Format File:** `.mp4` — H.264 + AAC 192 kbps (`Fragmented MP4` default).
* **Preset Kualitas:**
  * `Light`: maks. 1280×720, 30 fps, ~4 Mbps video
  * `Balanced` *(default)*: maks. 1920×1080, 30 fps, ~8 Mbps video
  * `High`: resolusi native (dibulatkan genap), 60 fps, ~18 Mbps video
* **Aturan Skala:** *Aspect ratio* selalu dipertahankan; tidak pernah melakukan *upscale* jika sumber lebih kecil dari batas preset.
* **Lokasi Default:** `%USERPROFILE%\Videos\RecNow\RecNow_YYYY-MM-DD_HH-mm-ss.mp4`
* **Panel Selesai (`Finished`):** Menampilkan nama file, durasi, ukuran file, serta aksi **Play**, **Open Folder**, **Copy Path**, dan **Delete**.

### 3.5 Perilaku Jendela & System Tray
* Saat `Idle`: klik tombol `X` menutup aplikasi sepenuhnya (dapat diubah menjadi sembunyi ke tray lewat opsi *Close to tray*).
* Saat `Countdown`, `Recording`, `Paused`, atau `Finalizing`: klik `X` menyembunyikan jendela ke *system tray* agar rekaman tidak terputus tanpa sengaja.

## 4. Di Luar Cakupan v1.0 (Roadmap v1.1+)
* Region capture lintas 2 monitor sekaligus.
* *Hot-swap* otomatis perangkat audio di tengah rekaman.
* Webcam overlay (PiP), efek sorot klik mouse, trim video bawaan, multi-track audio (`.mkv`).
* Porting macOS (`ScreenCaptureKit` + `VideoToolbox`).

## 5. Batasan OS yang Diketahui (Known Behavior)
* **Windows 10 Yellow Border:** Windows 10 menampilkan bingkai kuning tipis bawaan sistem di sekitar monitor atau jendela yang ditangkap WGC (pada mode Region, bingkai mengelilingi monitor sumber). API untuk menyembunyikan bingkai baru tersedia di Windows 11.
* **Windows SmartScreen:** Installer rilis awal tidak ditandatangani sertifikat OV/EV berbayar sehingga pengguna perlu memilih *More info → Run anyway* saat instalasi pertama.

## 6. Kriteria Penerimaan (Acceptance Criteria v1.0)
1. Rekaman 10 menit *Full Screen* (1080p/30fps) dengan audio internal YouTube + mikrofon tetap sinkron tanpa *audio drift* terasa (selisih di bawah 100 ms).
2. Saat tidak ada audio diputar selama 30 detik lalu audio kembali berbunyi, durasi dan sinkronisasi file hasil tetap akurat.
3. Mode *Pause* selama 15 detik lalu *Resume* menghasilkan video tanpa *freeze frame*.
4. Mode *Region* pada layar HiDPI scaling 150%–200% memotong area tepat sesuai pilihan user dan selalu menghasilkan dimensi genap (min. 64×64 px).
5. *Mini floating bar* tidak tampak sama sekali di hasil rekaman *Full Screen*.
6. Mematikan paksa proses (`taskkill /F`) di tengah rekaman `fMP4` tetap menyisakan file video yang bisa diputar hingga detik terakhir yang ter-flush.