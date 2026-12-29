//! WASAPI Loopback + Microphone capture, 4-point Hermite resampler (48 kHz stereo),
//! thread-safe ring buffers, 20 ms mixer, soft limiter, and lock-free level meters.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use windows::core::{Result, GUID, HSTRING, PCWSTR};
use windows::Win32::Media::Audio::{
    eCapture, eConsole, eRender, IAudioCaptureClient, IAudioClient, IMMDeviceEnumerator,
    MMDeviceEnumerator, AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED,
    AUDCLNT_STREAMFLAGS_LOOPBACK, WAVEFORMATEX, WAVEFORMATEXTENSIBLE,
};
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL};

use super::com::ComMtaGuard;

pub const TARGET_SAMPLE_RATE: u32 = 48_000;
pub const BLOCK_FRAMES_20MS: usize = 960; // 48_000 / 50
pub const BLOCK_SAMPLES_20MS: usize = BLOCK_FRAMES_20MS * 2; // stereo interleaved
const RING_CAPACITY_FRAMES: usize = 9_600; // 200 ms @ 48 kHz

const WAVE_FORMAT_PCM_TAG: u16 = 1;
const WAVE_FORMAT_IEEE_FLOAT_TAG: u16 = 3;
const WAVE_FORMAT_EXTENSIBLE_TAG: u16 = 0xFFFE;

// Standard Windows KSDATAFORMAT_SUBTYPE GUIDs (no extra crate feature needed).
const SUBTYPE_PCM: GUID = GUID::from_u128(0x00000001_0000_0010_8000_00aa00389b71);
const SUBTYPE_IEEE_FLOAT: GUID = GUID::from_u128(0x00000003_0000_0010_8000_00aa00389b71);

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct AudioLevels {
    pub system_rms: f32,
    pub system_peak: f32,
    pub mic_rms: f32,
    pub mic_peak: f32,
    pub system_disconnected: bool,
    pub mic_disconnected: bool,
}

#[derive(Default)]
pub struct AtomicMeter {
    rms: AtomicU32,
    peak: AtomicU32,
}

impl AtomicMeter {
    pub fn set(&self, rms: f32, peak: f32) {
        self.rms
            .store(rms.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
        self.peak
            .store(peak.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
    }

    pub fn get(&self) -> (f32, f32) {
        (
            f32::from_bits(self.rms.load(Ordering::Relaxed)),
            f32::from_bits(self.peak.load(Ordering::Relaxed)),
        )
    }
}

fn compute_meter(frames: &[[f32; 2]]) -> (f32, f32) {
    if frames.is_empty() {
        return (0.0, 0.0);
    }
    let mut sum_sq = 0.0f64;
    let mut peak = 0.0f32;
    for &[l, r] in frames {
        let m = 0.5 * (l.abs() + r.abs());
        if m > peak {
            peak = m;
        }
        sum_sq += (l as f64) * (l as f64) + (r as f64) * (r as f64);
    }
    let rms = (sum_sq / (frames.len() as f64 * 2.0)).sqrt() as f32;
    (rms.clamp(0.0, 1.0), peak.clamp(0.0, 1.0))
}

#[inline]
pub fn soft_limit(x: f32) -> f32 {
    let limited = if x.abs() > 0.85 { x.tanh() * 0.98 } else { x };
    limited.clamp(-0.98, 0.98)
}

/// 4-point Hermite (Catmull-Rom) cubic stereo resampler to 48 kHz.
pub struct HermiteResampler {
    step: f64,
    pos: f64,
    history: VecDeque<[f32; 2]>,
    passthrough: bool,
}

impl HermiteResampler {
    pub fn new(src_rate: u32, dst_rate: u32) -> Self {
        let sr = src_rate.max(1);
        let dr = dst_rate.max(1);
        let passthrough = sr == dr;
        let mut history = VecDeque::with_capacity(1024);
        if !passthrough {
            // Prime with 4 zero frames so interpolation has valid neighbors immediately.
            for _ in 0..4 {
                history.push_back([0.0, 0.0]);
            }
        }
        Self {
            step: sr as f64 / dr as f64,
            pos: 1.0,
            history,
            passthrough,
        }
    }

    #[inline]
    fn hermite(y0: f32, y1: f32, y2: f32, y3: f32, t: f32) -> f32 {
        let c0 = y1;
        let c1 = 0.5 * (y2 - y0);
        let c2 = y0 - 2.5 * y1 + 2.0 * y2 - 0.5 * y3;
        let c3 = 0.5 * (y3 - y0) + 1.5 * (y1 - y2);
        ((c3 * t + c2) * t + c1) * t + c0
    }

    pub fn process(&mut self, input: &[[f32; 2]], output: &mut Vec<[f32; 2]>) {
        output.clear();
        if self.passthrough {
            output.extend_from_slice(input);
            return;
        }
        self.history.extend(input.iter().copied());

        while self.pos + 2.0 < self.history.len() as f64 {
            let idx = self.pos.floor() as usize;
            let frac = (self.pos - idx as f64) as f32;
            let f0 = self.history[idx - 1];
            let f1 = self.history[idx];
            let f2 = self.history[idx + 1];
            let f3 = self.history[idx + 2];

            let l = Self::hermite(f0[0], f1[0], f2[0], f3[0], frac);
            let r = Self::hermite(f0[1], f1[1], f2[1], f3[1], frac);
            output.push([l, r]);

            self.pos += self.step;
        }

        // Discard consumed samples, keeping index `floor(pos) - 1` as index 0.
        let discard = (self.pos.floor() as usize).saturating_sub(1);
        if discard > 0 {
            let to_drain = discard.min(self.history.len());
            self.history.drain(0..to_drain);
            self.pos -= to_drain as f64;
        }
    }
}

/// Bounded circular stereo buffer that drops oldest frames on overflow.
pub struct StereoRingBuffer {
    buf: VecDeque<[f32; 2]>,
    capacity: usize,
}

impl StereoRingBuffer {
    pub fn new(capacity: usize) -> Self {
        Self {
            buf: VecDeque::with_capacity(capacity),
            capacity: capacity.max(BLOCK_FRAMES_20MS),
        }
    }

    pub fn push(&mut self, frames: &[[f32; 2]]) {
        for &f in frames {
            if self.buf.len() >= self.capacity {
                self.buf.pop_front();
            }
            self.buf.push_back(f);
        }
    }

    pub fn pop_into(&mut self, out: &mut [[f32; 2]]) -> usize {
        let n = out.len().min(self.buf.len());
        for dst in out.iter_mut().take(n) {
            *dst = self.buf.pop_front().unwrap_or([0.0, 0.0]);
        }
        n
    }

    pub fn clear(&mut self) {
        self.buf.clear();
    }
}

/// Mixes loopback & mic stereo blocks into 20 ms interleaved `i16` PCM with silence padding
/// and soft limiting.
pub fn mix_block_20ms(
    loopback: &[[f32; 2]],
    mic: &[[f32; 2]],
    system_gain: f32,
    mic_gain: f32,
) -> [i16; BLOCK_SAMPLES_20MS] {
    let mut out = [0i16; BLOCK_SAMPLES_20MS];
    for i in 0..BLOCK_FRAMES_20MS {
        let lb = loopback.get(i).copied().unwrap_or([0.0, 0.0]);
        let mc = mic.get(i).copied().unwrap_or([0.0, 0.0]);
        let l = soft_limit(lb[0] * system_gain + mc[0] * mic_gain);
        let r = soft_limit(lb[1] * system_gain + mc[1] * mic_gain);
        out[i * 2] = (l * i16::MAX as f32).round() as i16;
        out[i * 2 + 1] = (r * i16::MAX as f32).round() as i16;
    }
    out
}

#[derive(Debug, Clone, Copy)]
enum SampleFormat {
    Float32,
    Int16,
}

#[derive(Debug, Clone, Copy)]
struct ParsedWaveFormat {
    sample_rate: u32,
    channels: usize,
    sample_format: SampleFormat,
}

unsafe fn parse_wave_format(pwfx: *const WAVEFORMATEX) -> Option<ParsedWaveFormat> {
    if pwfx.is_null() {
        return None;
    }
    let wf = *pwfx;
    let sample_rate = wf.nSamplesPerSec;
    let channels = wf.nChannels as usize;
    if channels == 0 || sample_rate == 0 {
        return None;
    }

    let sample_format = match wf.wFormatTag {
        WAVE_FORMAT_IEEE_FLOAT_TAG if wf.wBitsPerSample == 32 => SampleFormat::Float32,
        WAVE_FORMAT_PCM_TAG if wf.wBitsPerSample == 16 => SampleFormat::Int16,
        WAVE_FORMAT_EXTENSIBLE_TAG => {
            let ext = *(pwfx as *const WAVEFORMATEXTENSIBLE);
            let sub = ext.SubFormat;
            if sub == SUBTYPE_IEEE_FLOAT && wf.wBitsPerSample == 32 {
                SampleFormat::Float32
            } else if sub == SUBTYPE_PCM && wf.wBitsPerSample == 16 {
                SampleFormat::Int16
            } else {
                return None;
            }
        }
        _ => return None,
    };

    Some(ParsedWaveFormat {
        sample_rate,
        channels,
        sample_format,
    })
}

unsafe fn decode_packet_to_stereo(
    data: *const u8,
    frames: usize,
    fmt: ParsedWaveFormat,
    silent: bool,
    out: &mut Vec<[f32; 2]>,
) {
    out.clear();
    out.reserve(frames);
    if silent || data.is_null() {
        out.resize(frames, [0.0, 0.0]);
        return;
    }

    let ch = fmt.channels;
    match fmt.sample_format {
        SampleFormat::Float32 => {
            let slice = std::slice::from_raw_parts(data as *const f32, frames * ch);
            for frame in slice.chunks_exact(ch) {
                let l = frame[0];
                let r = if ch >= 2 { frame[1] } else { l };
                out.push([l, r]);
            }
        }
        SampleFormat::Int16 => {
            let slice = std::slice::from_raw_parts(data as *const i16, frames * ch);
            let scale = 1.0 / 32768.0f32;
            for frame in slice.chunks_exact(ch) {
                let l = frame[0] as f32 * scale;
                let r = if ch >= 2 { frame[1] as f32 * scale } else { l };
                out.push([l, r]);
            }
        }
    }
}

fn capture_thread_main(
    is_loopback: bool,
    device_id: Option<String>,
    ring: Arc<Mutex<StereoRingBuffer>>,
    meter: Arc<AtomicMeter>,
    disconnected: Arc<AtomicBool>,
    stop_flag: Arc<AtomicBool>,
) {
    let Ok(_com) = ComMtaGuard::new() else {
        disconnected.store(true, Ordering::SeqCst);
        return;
    };

    let init_res: Result<(IAudioClient, IAudioCaptureClient, ParsedWaveFormat)> = (|| unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;

        let device = if is_loopback {
            enumerator.GetDefaultAudioEndpoint(eRender, eConsole)?
        } else if let Some(ref id) = device_id {
            let wide = HSTRING::from(id.as_str());
            match enumerator.GetDevice(PCWSTR(wide.as_ptr())) {
                Ok(dev) => dev,
                Err(_) => enumerator.GetDefaultAudioEndpoint(eCapture, eConsole)?,
            }
        } else {
            enumerator.GetDefaultAudioEndpoint(eCapture, eConsole)?
        };

        let audio_client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
        let pwfx = audio_client.GetMixFormat()?;
        let parsed = parse_wave_format(pwfx);
        if parsed.is_none() {
            CoTaskMemFree(Some(pwfx.cast()));
            return Err(windows::core::Error::from_win32());
        }
        let fmt = parsed.unwrap();

        let stream_flags = if is_loopback {
            AUDCLNT_STREAMFLAGS_LOOPBACK
        } else {
            0
        };
        // 100 ms shared-mode buffer (in 100 ns units).
        let hns_buffer_duration: i64 = 1_000_000;
        let res = audio_client.Initialize(
            AUDCLNT_SHAREMODE_SHARED,
            stream_flags,
            hns_buffer_duration,
            0,
            pwfx,
            None,
        );
        CoTaskMemFree(Some(pwfx.cast()));
        res?;

        let capture_client: IAudioCaptureClient = audio_client.GetService()?;
        audio_client.Start()?;
        Ok((audio_client, capture_client, fmt))
    })();

    let (audio_client, capture_client, fmt) = match init_res {
        Ok(v) => v,
        Err(_) => {
            disconnected.store(true, Ordering::SeqCst);
            return;
        }
    };

    let mut resampler = HermiteResampler::new(fmt.sample_rate, TARGET_SAMPLE_RATE);
    let mut raw_stereo: Vec<[f32; 2]> = Vec::with_capacity(2048);
    let mut resampled: Vec<[f32; 2]> = Vec::with_capacity(2048);

    while !stop_flag.load(Ordering::Relaxed) {
        let mut had_error = false;
        loop {
            let next_len = match unsafe { capture_client.GetNextPacketSize() } {
                Ok(n) => n,
                Err(_) => {
                    had_error = true;
                    break;
                }
            };
            if next_len == 0 {
                break;
            }

            let mut data_ptr = std::ptr::null_mut();
            let mut num_frames: u32 = 0;
            let mut flags: u32 = 0;
            if unsafe {
                capture_client.GetBuffer(&mut data_ptr, &mut num_frames, &mut flags, None, None)
            }
            .is_err()
            {
                had_error = true;
                break;
            }

            let silent = (flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32) != 0;
            unsafe {
                decode_packet_to_stereo(
                    data_ptr,
                    num_frames as usize,
                    fmt,
                    silent,
                    &mut raw_stereo,
                );
                let _ = capture_client.ReleaseBuffer(num_frames);
            }

            if silent {
                meter.set(0.0, 0.0);
            } else {
                let (rms, peak) = compute_meter(&raw_stereo);
                meter.set(rms, peak);
            }

            resampler.process(&raw_stereo, &mut resampled);
            if !resampled.is_empty() {
                let mut g = match ring.lock() {
                    Ok(g) => g,
                    Err(p) => p.into_inner(),
                };
                g.push(&resampled);
            }
        }

        if had_error {
            disconnected.store(true, Ordering::SeqCst);
            break;
        }

        thread::sleep(Duration::from_millis(8));
    }

    meter.set(0.0, 0.0);
    unsafe {
        let _ = audio_client.Stop();
    }
}

pub struct AudioCaptureEngine {
    system_ring: Arc<Mutex<StereoRingBuffer>>,
    mic_ring: Arc<Mutex<StereoRingBuffer>>,
    system_meter: Arc<AtomicMeter>,
    mic_meter: Arc<AtomicMeter>,
    system_disconnected: Arc<AtomicBool>,
    mic_disconnected: Arc<AtomicBool>,
    stop_flag: Arc<AtomicBool>,
    threads: Vec<JoinHandle<()>>,
}

impl AudioCaptureEngine {
    pub fn start(system_enabled: bool, mic_enabled: bool, mic_device_id: Option<String>) -> Self {
        let system_ring = Arc::new(Mutex::new(StereoRingBuffer::new(RING_CAPACITY_FRAMES)));
        let mic_ring = Arc::new(Mutex::new(StereoRingBuffer::new(RING_CAPACITY_FRAMES)));
        let system_meter = Arc::new(AtomicMeter::default());
        let mic_meter = Arc::new(AtomicMeter::default());
        let system_disconnected = Arc::new(AtomicBool::new(false));
        let mic_disconnected = Arc::new(AtomicBool::new(false));
        let stop_flag = Arc::new(AtomicBool::new(false));
        let mut threads = Vec::with_capacity(2);

        if system_enabled {
            let r = Arc::clone(&system_ring);
            let m = Arc::clone(&system_meter);
            let d = Arc::clone(&system_disconnected);
            let s = Arc::clone(&stop_flag);
            threads.push(thread::spawn(move || {
                capture_thread_main(true, None, r, m, d, s);
            }));
        }

        if mic_enabled {
            let r = Arc::clone(&mic_ring);
            let m = Arc::clone(&mic_meter);
            let d = Arc::clone(&mic_disconnected);
            let s = Arc::clone(&stop_flag);
            threads.push(thread::spawn(move || {
                capture_thread_main(false, mic_device_id, r, m, d, s);
            }));
        }

        Self {
            system_ring,
            mic_ring,
            system_meter,
            mic_meter,
            system_disconnected,
            mic_disconnected,
            stop_flag,
            threads,
        }
    }

    pub fn levels(&self) -> AudioLevels {
        let (system_rms, system_peak) = self.system_meter.get();
        let (mic_rms, mic_peak) = self.mic_meter.get();
        AudioLevels {
            system_rms,
            system_peak,
            mic_rms,
            mic_peak,
            system_disconnected: self.system_disconnected.load(Ordering::Relaxed),
            mic_disconnected: self.mic_disconnected.load(Ordering::Relaxed),
        }
    }

    /// Pops up to 960 frames (20 ms) from each ring buffer, zero-pads missing frames,
    /// mixes with gain, applies soft limiter, and returns interleaved `i16` PCM.
    pub fn pop_mixed_20ms_i16(&self, system_gain: f32, mic_gain: f32) -> [i16; BLOCK_SAMPLES_20MS] {
        let mut lb = [[0.0f32; 2]; BLOCK_FRAMES_20MS];
        let mut mc = [[0.0f32; 2]; BLOCK_FRAMES_20MS];

        if let Ok(mut g) = self.system_ring.lock() {
            let _ = g.pop_into(&mut lb);
        }
        if let Ok(mut g) = self.mic_ring.lock() {
            let _ = g.pop_into(&mut mc);
        }

        mix_block_20ms(&lb, &mc, system_gain, mic_gain)
    }

    pub fn drain_buffers(&self) {
        if let Ok(mut g) = self.system_ring.lock() {
            g.clear();
        }
        if let Ok(mut g) = self.mic_ring.lock() {
            g.clear();
        }
    }

    pub fn stop(&mut self) {
        self.stop_flag.store(true, Ordering::SeqCst);
        for h in self.threads.drain(..) {
            let _ = h.join();
        }
    }
}

impl Drop for AudioCaptureEngine {
    fn drop(&mut self) {
        self.stop();
    }
}
