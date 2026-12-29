# DESIGN — RecNow v1.0.0

## 1. Karakter Visual & Filosofi
* **Gaya:** Flat Dark Minimal — terinspirasi utilitas native Windows 11/10 yang tenang, kontras jelas, tanpa gradien mencolok, tanpa bayangan berat, dan tanpa animasi berlebih.
* **Tipografi:** Font native sistem (`Segoe UI Variable Text`, fallback `Segoe UI`, `system-ui`). Angka timer dan dimensi menggunakan `tabular-nums` agar lebar teks tidak melompat saat angka berjalan.
* **Bahasa UI:** English (ringkas, kata kerja langsung).

## 2. Palet Warna (CSS Variables)
| Token | Hex | Penggunaan |
| :--- | :--- | :--- |
| `--bg-base` | `#121316` | Latar belakang utama jendela |
| `--bg-surface` | `#1B1D22` | Kartu kontrol, kotak preview, dropdown |
| `--bg-hover` | `#252830` | Hover tombol sekunder & item list |
| `--border` | `#2A2E37` | Garis pemisah tipis (1 px) |
| `--text-primary` | `#F2F4F8` | Judul, label utama, timer |
| `--text-secondary` | `#969CAA` | Subtitle, metadata file, info hotkey |
| `--accent-rec` | `#E5484D` | Tombol Record, indikator merah aktif |
| `--accent-rec-hover` | `#F05A5E` | Hover tombol Record |
| `--accent-blue` | `#4C8BF5` | Pilihan aktif tab mode, border Region |
| `--accent-ok` | `#30A46C` | Meter audio normal & badge selesai |
| `--accent-warn` | `#F5A524` | Meter audio mendekati clipping & peringatan device |

## 3. Konfigurasi Jendela
1. **Main Window (`label: "main"`):**
   * Ukuran tetap: `440 × 620` logical px (`resizable: false`, *centered*).
   * Menggunakan native titlebar (`decorations: true`) dengan mode gelap DWM (`DWMWA_USE_IMMERSIVE_DARK_MODE = 20`).
   * Otomatis disembunyikan saat `Countdown` selesai dan `Recording` dimulai.
2. **Region Overlay (`label: "region-overlay"`):**
   * Frameless, transparan, selalu di atas, mencakup seluruh dimensi fisik **satu monitor aktif**.
   * Latar belakang gelap semi-transparan `rgba(0, 0, 0, 0.35)` dengan area seleksi bersih (*cut-out*).
   * Border seleksi 2 px `--accent-blue`, badge dimensi `1280 × 720` di sudut kiri atas area seleksi, petunjuk singkat di tengah bawah: `Drag to select area • Press Esc to cancel`.
3. **Mini Floating Bar (`label: "floating-bar"`):**
   * Ukuran: `280 × 44` logical px, frameless, `alwaysOnTop: true`, `skipTaskbar: true`, sudut membulat `10 px`, posisi default di tengah bawah layar (di atas taskbar, bisa di-drag).
   * **Wajib** diberi `WDA_EXCLUDEFROMCAPTURE` sebelum ditampilkan agar tidak pernah ikut terekam.
   * Isi satu baris: `[● / ❚❚]` `[00:01:24]` `[Pause/Resume]` `[Stop]` `[⚠ icon jika audio fallback/disconnected]`.

## 4. Tata Letak Main Window (State `Idle`)
Urutan vertikal padat & scannable (padding luar `16 px`, jarak antar blok `12 px`):
1. **Mode Segmented Tabs:** `[ Screen ] [ Window ] [ Region ]`
2. **Source Selector Row:** Dropdown Monitor / Window, atau ringkasan koordinat Region + tombol `Change Area` + icon refresh daftar sumber.
3. **Smart Preview Box (`aspect-video`, rounded `8 px`):**
   * Menampilkan frame real-time 10 FPS (`object-contain`, latar `#0A0B0D`).
   * Badge kecil di pojok kanan atas: `1920×1080 • Preview`.
   * *Empty state:* bila jendela ter-minimize atau belum ada Region terpilih, tampilkan teks tengah muted (tanpa spinner berkedip).
4. **Audio Control Card:**
   * Baris **System Audio:** Toggle On/Off + horizontal meter bar real-time + volume % ringan.
   * Baris **Microphone:** Toggle On/Off + dropdown device + volume slider + horizontal meter bar real-time.
5. **Quick Settings Row (2 kolom ringkas):**
   * Preset Dropdown: `Light (720p/30)` / `Balanced (1080p/30)` / `High (Native/60)`
   * Output & Options icon button (`Settings` drawer/modal kecil untuk: Output folder, Countdown `Off/3s`, Show cursor, Hotkeys, Close to tray, Open log folder).
6. **Primary CTA Bar:**
   * Tombol penuh tinggi `44 px` berwarna `--accent-rec`: `● Start Recording` dengan teks kecil hotkey di bawah atau samping (`Ctrl+Alt+R`).

## 5. State `Countdown`, `Finalizing`, `Finished` & Error
* **`Countdown`:** Floating bar menampilkan angka besar `3 → 2 → 1` + tombol `Cancel (Esc)`. Main window disembunyikan.
* **`Finalizing`:** Floating bar menampilkan teks `Saving…` (tombol nonaktif) agar user tahu file sedang di-flush.
* **`Finished`:** Main window muncul kembali menampilkan `FinishedCard` menggantikan preview box:
  * Nama file, durasi, ukuran file (MB), path singkat.
  * 4 tombol kompak: `Play`, `Open Folder`, `Copy Path`, `Delete` (dengan konfirmasi 1 klik inline `Confirm?`).
  * Tombol utama bawah: `New Recording`.
* **Error / Peringatan:** Banner inline ringkas di bagian atas main window (bukan popup native berulang), misalnya: `Hardware encoder unavailable — using software fallback` atau `Audio device disconnected — recording continued with silence`.