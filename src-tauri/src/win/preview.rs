//! Smart Preview engine: GPU downscale (max 640 px) @ 10 FPS + JPEG encode + Tauri Channel.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use jpeg_encoder::{ColorType, Encoder};
use tauri::ipc::Channel;

use super::capture::{CaptureTarget, WgcCapture};
use super::com::{ComMtaGuard, WinRtMtaGuard};
use super::d3d::{compute_preview_dimensions, BgraDownscaler, CropRect, D3dContext};

pub const PREVIEW_MAX_WIDTH: u32 = 640;
pub const PREVIEW_FPS: u32 = 10;
pub const PREVIEW_JPEG_QUALITY: u8 = 72;

#[derive(Debug, Clone)]
pub struct PreviewFrame {
    pub width: u32,
    pub height: u32,
    pub jpeg: Vec<u8>,
}

pub fn encode_rgb_jpeg(
    rgb: &[u8],
    width: u32,
    height: u32,
    quality: u8,
) -> std::result::Result<Vec<u8>, String> {
    let mut buf = Vec::with_capacity((width * height / 4).max(4096) as usize);
    let encoder = Encoder::new(&mut buf, quality);
    encoder
        .encode(rgb, width as u16, height as u16, ColorType::Rgb)
        .map_err(|e| e.to_string())?;
    Ok(buf)
}

pub struct PreviewSession {
    stop_flag: Arc<AtomicBool>,
    running: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl PreviewSession {
    pub fn start_with_callback<F>(
        target: CaptureTarget,
        crop: Option<CropRect>,
        show_cursor: bool,
        mut on_frame: F,
    ) -> Self
    where
        F: FnMut(PreviewFrame) + Send + 'static,
    {
        let stop_flag = Arc::new(AtomicBool::new(false));
        let running = Arc::new(AtomicBool::new(true));

        let stop_cb = Arc::clone(&stop_flag);
        let run_cb = Arc::clone(&running);

        let thread = thread::spawn(move || {
            let _com = match ComMtaGuard::new() {
                Ok(g) => g,
                Err(_) => {
                    run_cb.store(false, Ordering::SeqCst);
                    return;
                }
            };
            let _winrt = match WinRtMtaGuard::new() {
                Ok(g) => g,
                Err(_) => {
                    run_cb.store(false, Ordering::SeqCst);
                    return;
                }
            };
            let d3d = match D3dContext::new() {
                Ok(d) => d,
                Err(_) => {
                    run_cb.store(false, Ordering::SeqCst);
                    return;
                }
            };
            let mut capture = match WgcCapture::new_with_crop(&d3d, target, crop, show_cursor) {
                Ok(c) => c,
                Err(_) => {
                    run_cb.store(false, Ordering::SeqCst);
                    return;
                }
            };
            if capture.start().is_err() {
                run_cb.store(false, Ordering::SeqCst);
                return;
            }

            let mut downscaler: Option<BgraDownscaler> = None;
            let mut rgb_buf: Vec<u8> = Vec::new();
            let interval = Duration::from_millis(1000 / PREVIEW_FPS as u64);
            let mut next_tick = Instant::now();

            while !stop_cb.load(Ordering::Relaxed) && !capture.is_closed() {
                if let Some((tex, fw, fh, _)) = capture.latest_frame() {
                    let (pw, ph) = compute_preview_dimensions(fw, fh, PREVIEW_MAX_WIDTH);
                    let need_recreate = match downscaler.as_ref() {
                        Some(ds) => ds.in_size != (fw, fh) || ds.out_size != (pw, ph),
                        None => true,
                    };
                    if need_recreate {
                        downscaler = BgraDownscaler::new(&d3d, fw, fh, pw, ph).ok();
                    }

                    if let Some(ds) = downscaler.as_ref() {
                        if let Ok((w, h)) = ds.downscale_to_rgb(&d3d, &tex, &mut rgb_buf) {
                            if let Ok(jpeg) = encode_rgb_jpeg(&rgb_buf, w, h, PREVIEW_JPEG_QUALITY)
                            {
                                on_frame(PreviewFrame {
                                    width: w,
                                    height: h,
                                    jpeg,
                                });
                            }
                        }
                    }
                }

                next_tick += interval;
                let now = Instant::now();
                if next_tick > now {
                    let sleep_total = next_tick - now;
                    // Sleep in short slices so stop() responds promptly.
                    let slice = Duration::from_millis(15);
                    let deadline = Instant::now() + sleep_total;
                    while !stop_cb.load(Ordering::Relaxed) && Instant::now() < deadline {
                        let rem = deadline.saturating_duration_since(Instant::now());
                        thread::sleep(rem.min(slice));
                    }
                } else {
                    next_tick = now;
                }
            }

            capture.stop();
            run_cb.store(false, Ordering::SeqCst);
        });

        Self {
            stop_flag,
            running,
            thread: Some(thread),
        }
    }

    /// Streams raw JPEG bytes directly to the frontend via a Tauri v2 `Channel<Vec<u8>>`.
    pub fn start_channel(
        target: CaptureTarget,
        crop: Option<CropRect>,
        show_cursor: bool,
        channel: Channel<Vec<u8>>,
    ) -> Self {
        Self::start_with_callback(target, crop, show_cursor, move |frame| {
            let _ = channel.send(frame.jpeg);
        })
    }

    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }

    pub fn stop(&mut self) {
        self.stop_flag.store(true, Ordering::SeqCst);
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
        self.running.store(false, Ordering::SeqCst);
    }
}

impl Drop for PreviewSession {
    fn drop(&mut self) {
        self.stop();
    }
}
