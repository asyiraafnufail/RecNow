//! Windows Media Foundation H.264 encoder (fMP4/MP4) with D3D11 zero-copy + software fallback.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use windows::core::{Interface, Result, HSTRING, PCWSTR};
use windows::Win32::Graphics::Direct3D11::{
    ID3D11Texture2D, D3D11_CPU_ACCESS_READ, D3D11_MAPPED_SUBRESOURCE, D3D11_MAP_READ,
    D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_NV12, DXGI_SAMPLE_DESC};
use windows::Win32::Media::MediaFoundation::{
    IMF2DBuffer, IMFAttributes, IMFMediaType, IMFSinkWriter, MFAudioFormat_AAC, MFAudioFormat_PCM,
    MFCreateAttributes, MFCreateDXGISurfaceBuffer, MFCreateMediaType, MFCreateMemoryBuffer,
    MFCreateSample, MFCreateSinkWriterFromURL, MFMediaType_Audio, MFMediaType_Video, MFShutdown,
    MFStartup, MFTranscodeContainerType_FMPEG4, MFTranscodeContainerType_MPEG4, MFVideoFormat_H264,
    MFVideoFormat_NV12, MFVideoInterlace_Progressive, MFSTARTUP_NOSOCKET,
    MF_MT_AAC_AUDIO_PROFILE_LEVEL_INDICATION, MF_MT_AAC_PAYLOAD_TYPE,
    MF_MT_AUDIO_AVG_BYTES_PER_SECOND, MF_MT_AUDIO_BITS_PER_SAMPLE, MF_MT_AUDIO_BLOCK_ALIGNMENT,
    MF_MT_AUDIO_NUM_CHANNELS, MF_MT_AUDIO_SAMPLES_PER_SECOND, MF_MT_AVG_BITRATE, MF_MT_FRAME_RATE,
    MF_MT_FRAME_SIZE, MF_MT_INTERLACE_MODE, MF_MT_MAJOR_TYPE, MF_MT_PIXEL_ASPECT_RATIO,
    MF_MT_SUBTYPE, MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, MF_SINK_WRITER_D3D_MANAGER,
    MF_SINK_WRITER_DISABLE_THROTTLING, MF_TRANSCODE_CONTAINERTYPE, MF_VERSION,
};

use super::capture::{CaptureTarget, WgcCapture};
use super::d3d::{BgraToNv12Processor, D3dContext};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QualityPreset {
    Light,
    Balanced,
    High,
}

impl QualityPreset {
    pub fn fps(self) -> u32 {
        match self {
            QualityPreset::Light => 30,
            QualityPreset::Balanced => 30,
            QualityPreset::High => 60,
        }
    }

    pub fn bitrate(self) -> u32 {
        match self {
            QualityPreset::Light => 4_000_000,
            QualityPreset::Balanced => 8_000_000,
            QualityPreset::High => 18_000_000,
        }
    }

    pub fn max_bounds(self) -> Option<(u32, u32)> {
        match self {
            QualityPreset::Light => Some((1280, 720)),
            QualityPreset::Balanced => Some((1920, 1080)),
            QualityPreset::High => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContainerMode {
    Fmp4,
    Mp4,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EncoderBackend {
    Hardware,
    SoftwareFallback,
}

#[derive(Debug, Clone)]
pub struct EncoderConfig {
    pub output_path: PathBuf,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub bitrate: u32,
    pub container_mode: ContainerMode,
    pub allow_hardware: bool,
    pub enable_audio: bool,
}

#[derive(Debug, Clone)]
pub struct RecordingReport {
    pub output_path: PathBuf,
    pub backend: EncoderBackend,
    pub container: ContainerMode,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub frames_written: u64,
    pub duration_sec: f64,
}

/// Computes even output dimensions preserving aspect ratio without upscaling.
pub fn compute_output_dimensions(src_w: u32, src_h: u32, preset: QualityPreset) -> (u32, u32) {
    let sw = src_w.max(2) as f64;
    let sh = src_h.max(2) as f64;

    let scale = match preset.max_bounds() {
        Some((max_w, max_h)) => {
            let sx = max_w as f64 / sw;
            let sy = max_h as f64 / sh;
            sx.min(sy).min(1.0)
        }
        None => 1.0,
    };

    let out_w = ((sw * scale).floor() as u32 & !1).max(2);
    let out_h = ((sh * scale).floor() as u32 & !1).max(2);
    (out_w, out_h)
}

#[inline]
fn pack_ratio(hi: u32, lo: u32) -> u64 {
    ((hi as u64) << 32) | (lo as u64)
}

/// Monotonic master clock supporting pause/resume without PTS jumps.
pub struct MasterClock {
    t0: Instant,
    paused_total: Duration,
    pause_start: Option<Instant>,
}

impl MasterClock {
    pub fn new() -> Self {
        Self {
            t0: Instant::now(),
            paused_total: Duration::ZERO,
            pause_start: None,
        }
    }

    pub fn pause(&mut self) {
        if self.pause_start.is_none() {
            self.pause_start = Some(Instant::now());
        }
    }

    pub fn resume(&mut self) {
        if let Some(start) = self.pause_start.take() {
            self.paused_total += start.elapsed();
        }
    }

    pub fn is_paused(&self) -> bool {
        self.pause_start.is_some()
    }

    pub fn elapsed_active(&self) -> Duration {
        let now = self.pause_start.unwrap_or_else(Instant::now);
        now.saturating_duration_since(self.t0)
            .saturating_sub(self.paused_total)
    }

    pub fn pts_100ns(&self) -> i64 {
        (self.elapsed_active().as_nanos() / 100) as i64
    }
}

impl Default for MasterClock {
    fn default() -> Self {
        Self::new()
    }
}

/// RAII guard for Media Foundation startup/shutdown.
pub struct MfGuard;

impl MfGuard {
    pub fn new() -> Result<Self> {
        unsafe { MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET)? };
        Ok(Self)
    }
}

impl Drop for MfGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = MFShutdown();
        }
    }
}

pub struct MfVideoEncoder {
    writer: IMFSinkWriter,
    video_stream_index: u32,
    audio_stream_index: Option<u32>,
    pub backend: EncoderBackend,
    pub container: ContainerMode,
    pub width: u32,
    pub height: u32,
    staging_nv12: Option<ID3D11Texture2D>,
    _mf_guard: MfGuard,
}

fn try_create_writer(
    d3d: &D3dContext,
    config: &EncoderConfig,
    backend: EncoderBackend,
    container: ContainerMode,
) -> Result<(IMFSinkWriter, u32, Option<u32>)> {
    let width = (config.width & !1).max(2);
    let height = (config.height & !1).max(2);
    let fps = config.fps.max(1);

    if let Some(parent) = config.output_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }

    let url = HSTRING::from(config.output_path.as_os_str());
    let mut attrs: Option<IMFAttributes> = None;
    unsafe {
        MFCreateAttributes(&mut attrs, 4)?;
    }
    let attrs = attrs.ok_or_else(windows::core::Error::from_win32)?;

    unsafe {
        let hw_flag = if backend == EncoderBackend::Hardware {
            1u32
        } else {
            0u32
        };
        attrs.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, hw_flag)?;
        attrs.SetUINT32(&MF_SINK_WRITER_DISABLE_THROTTLING, 1)?;
        let container_guid = match container {
            ContainerMode::Fmp4 => MFTranscodeContainerType_FMPEG4,
            ContainerMode::Mp4 => MFTranscodeContainerType_MPEG4,
        };
        attrs.SetGUID(&MF_TRANSCODE_CONTAINERTYPE, &container_guid)?;
        if backend == EncoderBackend::Hardware {
            attrs.SetUnknown(&MF_SINK_WRITER_D3D_MANAGER, &d3d.dxgi_manager)?;
        }
    }

    let writer = unsafe { MFCreateSinkWriterFromURL(PCWSTR(url.as_ptr()), None, Some(&attrs))? };

    let output_type: IMFMediaType = unsafe { MFCreateMediaType()? };
    unsafe {
        output_type.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        output_type.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_H264)?;
        output_type.SetUINT32(&MF_MT_AVG_BITRATE, config.bitrate)?;
        output_type.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
        output_type.SetUINT64(&MF_MT_FRAME_SIZE, pack_ratio(width, height))?;
        output_type.SetUINT64(&MF_MT_FRAME_RATE, pack_ratio(fps, 1))?;
        output_type.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pack_ratio(1, 1))?;
    }
    let video_stream_index = unsafe { writer.AddStream(&output_type)? };

    let input_type: IMFMediaType = unsafe { MFCreateMediaType()? };
    unsafe {
        input_type.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        input_type.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12)?;
        input_type.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
        input_type.SetUINT64(&MF_MT_FRAME_SIZE, pack_ratio(width, height))?;
        input_type.SetUINT64(&MF_MT_FRAME_RATE, pack_ratio(fps, 1))?;
        input_type.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pack_ratio(1, 1))?;
    }
    unsafe {
        writer.SetInputMediaType(video_stream_index, &input_type, None)?;
    }

    let audio_stream_index = if config.enable_audio {
        let aac_out: IMFMediaType = unsafe { MFCreateMediaType()? };
        unsafe {
            aac_out.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
            aac_out.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_AAC)?;
            aac_out.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
            aac_out.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, 48_000)?;
            aac_out.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2)?;
            aac_out.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, 24_000)?; // 192 kbps
            aac_out.SetUINT32(&MF_MT_AAC_PAYLOAD_TYPE, 0)?;
            aac_out.SetUINT32(&MF_MT_AAC_AUDIO_PROFILE_LEVEL_INDICATION, 0x29)?;
        }
        let a_idx = unsafe { writer.AddStream(&aac_out)? };

        let pcm_in: IMFMediaType = unsafe { MFCreateMediaType()? };
        unsafe {
            pcm_in.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
            pcm_in.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM)?;
            pcm_in.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
            pcm_in.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, 48_000)?;
            pcm_in.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2)?;
            pcm_in.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 4)?;
            pcm_in.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, 192_000)?;
            writer.SetInputMediaType(a_idx, &pcm_in, None)?;
        }
        Some(a_idx)
    } else {
        None
    };

    unsafe {
        writer.BeginWriting()?;
    }

    Ok((writer, video_stream_index, audio_stream_index))
}

impl MfVideoEncoder {
    pub fn new(d3d: &D3dContext, config: &EncoderConfig) -> Result<Self> {
        let mf_guard = MfGuard::new()?;
        let width = (config.width & !1).max(2);
        let height = (config.height & !1).max(2);

        let mut attempts = Vec::with_capacity(4);
        if config.allow_hardware {
            attempts.push((EncoderBackend::Hardware, config.container_mode));
            if config.container_mode == ContainerMode::Fmp4 {
                attempts.push((EncoderBackend::Hardware, ContainerMode::Mp4));
            }
        }
        attempts.push((EncoderBackend::SoftwareFallback, config.container_mode));
        if config.container_mode == ContainerMode::Fmp4 {
            attempts.push((EncoderBackend::SoftwareFallback, ContainerMode::Mp4));
        }

        let mut last_err = None;
        for (backend, container) in attempts {
            match try_create_writer(d3d, config, backend, container) {
                Ok((writer, video_stream_index, audio_stream_index)) => {
                    return Ok(Self {
                        writer,
                        video_stream_index,
                        audio_stream_index,
                        backend,
                        container,
                        width,
                        height,
                        staging_nv12: None,
                        _mf_guard: mf_guard,
                    });
                }
                Err(err) => {
                    last_err = Some(err);
                }
            }
        }

        Err(last_err.unwrap_or_else(windows::core::Error::from_win32))
    }

    fn ensure_staging_nv12(&mut self, d3d: &D3dContext) -> Result<ID3D11Texture2D> {
        if let Some(tex) = &self.staging_nv12 {
            return Ok(tex.clone());
        }
        let desc = D3D11_TEXTURE2D_DESC {
            Width: self.width,
            Height: self.height,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_NV12,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            MiscFlags: 0,
        };
        let mut tex = None;
        unsafe {
            d3d.device.CreateTexture2D(&desc, None, Some(&mut tex))?;
        }
        let tex = tex.ok_or_else(windows::core::Error::from_win32)?;
        self.staging_nv12 = Some(tex.clone());
        Ok(tex)
    }

    pub fn write_nv12_texture(
        &mut self,
        d3d: &D3dContext,
        nv12_tex: &ID3D11Texture2D,
        pts_100ns: i64,
        duration_100ns: i64,
    ) -> Result<()> {
        let buffer = if self.backend == EncoderBackend::Hardware {
            let buf = unsafe {
                MFCreateDXGISurfaceBuffer(&ID3D11Texture2D::IID, nv12_tex, 0, false)?
            };
            let buf2d: IMF2DBuffer = buf.cast()?;
            let len = unsafe { buf2d.GetContiguousLength()? };
            unsafe { buf.SetCurrentLength(len)? };
            buf
        } else {
            let staging = self.ensure_staging_nv12(d3d)?;
            unsafe {
                d3d.context.CopyResource(&staging, nv12_tex);
            }
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            unsafe {
                d3d.context
                    .Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
            }

            let w = self.width as usize;
            let h = self.height as usize;
            let total_bytes = w * h * 3 / 2;
            let buf = unsafe { MFCreateMemoryBuffer(total_bytes as u32)? };

            let mut dst_ptr = std::ptr::null_mut();
            unsafe {
                buf.Lock(&mut dst_ptr, None, None)?;
            }

            let src_pitch = mapped.RowPitch as usize;
            let src_base = mapped.pData as *const u8;
            unsafe {
                // Y plane: h rows of w bytes.
                for row in 0..h {
                    std::ptr::copy_nonoverlapping(
                        src_base.add(row * src_pitch),
                        dst_ptr.add(row * w),
                        w,
                    );
                }
                // Interleaved UV plane: h/2 rows of w bytes.
                let src_uv_base = src_base.add(h * src_pitch);
                let dst_uv_base = dst_ptr.add(h * w);
                for row in 0..(h / 2) {
                    std::ptr::copy_nonoverlapping(
                        src_uv_base.add(row * src_pitch),
                        dst_uv_base.add(row * w),
                        w,
                    );
                }
                let _ = buf.Unlock();
                buf.SetCurrentLength(total_bytes as u32)?;
                d3d.context.Unmap(&staging, 0);
            }
            buf
        };

        let sample = unsafe { MFCreateSample()? };
        unsafe {
            sample.AddBuffer(&buffer)?;
            sample.SetSampleTime(pts_100ns)?;
            sample.SetSampleDuration(duration_100ns)?;
            self.writer.WriteSample(self.video_stream_index, &sample)?;
        }
        Ok(())
    }

    pub fn write_audio_pcm_i16(
        &mut self,
        pcm_i16: &[i16],
        pts_100ns: i64,
        duration_100ns: i64,
    ) -> Result<()> {
        let Some(audio_idx) = self.audio_stream_index else {
            return Ok(());
        };
        let byte_len = std::mem::size_of_val(pcm_i16);
        let buf = unsafe { MFCreateMemoryBuffer(byte_len as u32)? };
        let mut dst_ptr = std::ptr::null_mut();
        unsafe {
            buf.Lock(&mut dst_ptr, None, None)?;
            std::ptr::copy_nonoverlapping(pcm_i16.as_ptr() as *const u8, dst_ptr, byte_len);
            let _ = buf.Unlock();
            buf.SetCurrentLength(byte_len as u32)?;
        }
        let sample = unsafe { MFCreateSample()? };
        unsafe {
            sample.AddBuffer(&buf)?;
            sample.SetSampleTime(pts_100ns)?;
            sample.SetSampleDuration(duration_100ns)?;
            self.writer.WriteSample(audio_idx, &sample)?;
        }
        Ok(())
    }

    pub fn finalize(self) -> Result<()> {
        unsafe { self.writer.Finalize() }
    }
}

/// Records a video-only clip from the given WGC target for `duration`.
/// Duplicates the latest captured frame when the screen is static to keep pacing steady.
#[allow(clippy::too_many_arguments)]
pub fn record_video_only(
    d3d: &D3dContext,
    target: CaptureTarget,
    output_path: PathBuf,
    preset: QualityPreset,
    container_mode: ContainerMode,
    allow_hardware: bool,
    show_cursor: bool,
    duration: Duration,
) -> Result<RecordingReport> {
    let mut capture = WgcCapture::new(d3d, target, show_cursor)?;
    let (src_w, src_h) = capture.size();
    let (out_w, out_h) = compute_output_dimensions(src_w, src_h, preset);
    let fps = preset.fps();
    let bitrate = preset.bitrate();

    let config = EncoderConfig {
        output_path: output_path.clone(),
        width: out_w,
        height: out_h,
        fps,
        bitrate,
        container_mode,
        allow_hardware,
        enable_audio: false,
    };

    let mut encoder = MfVideoEncoder::new(d3d, &config)?;
    let backend = encoder.backend;
    let actual_container = encoder.container;

    // Small NV12 texture ring so the hardware MFT always receives a clean surface.
    let mut nv12_ring = Vec::with_capacity(4);
    for _ in 0..4 {
        nv12_ring.push(d3d.create_nv12_texture(out_w, out_h)?);
    }

    let mut vp = BgraToNv12Processor::new(d3d, src_w, src_h, out_w, out_h)?;
    capture.start()?;

    // Wait briefly for the very first WGC frame before starting the clock.
    let wait_start = Instant::now();
    while capture.latest_frame().is_none() && wait_start.elapsed() < Duration::from_secs(2) {
        std::thread::sleep(Duration::from_millis(5));
    }

    let clock = MasterClock::new();
    let frame_interval = Duration::from_nanos(1_000_000_000 / fps as u64);
    let duration_100ns = (10_000_000 / fps) as i64;

    let mut next_tick = Instant::now();
    let mut frames_written: u64 = 0;

    while clock.elapsed_active() < duration && !capture.is_closed() {
        if let Some((bgra_tex, frame_w, frame_h, _)) = capture.latest_frame() {
            if vp.in_size != (frame_w, frame_h) {
                vp = BgraToNv12Processor::new(d3d, frame_w, frame_h, out_w, out_h)?;
            }

            let nv12_tex = &nv12_ring[(frames_written as usize) % nv12_ring.len()];
            vp.convert(&bgra_tex, nv12_tex)?;

            let pts = clock.pts_100ns();
            encoder.write_nv12_texture(d3d, nv12_tex, pts, duration_100ns)?;
            frames_written += 1;
        }

        next_tick += frame_interval;
        let now = Instant::now();
        if next_tick > now {
            std::thread::sleep(next_tick - now);
        } else {
            next_tick = now;
        }
    }

    let elapsed = clock.elapsed_active().as_secs_f64();
    capture.stop();
    encoder.finalize()?;

    Ok(RecordingReport {
        output_path,
        backend,
        container: actual_container,
        width: out_w,
        height: out_h,
        fps,
        frames_written,
        duration_sec: elapsed,
    })
}
