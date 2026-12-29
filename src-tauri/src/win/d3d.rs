//! Direct3D 11 device, IMFDXGIDeviceManager, GPU crop, and BGRA -> NV12 VideoProcessor helpers.

use serde::{Deserialize, Serialize};
use windows::core::{Interface, Result};
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_HARDWARE, D3D_FEATURE_LEVEL, D3D_FEATURE_LEVEL_10_0, D3D_FEATURE_LEVEL_10_1,
    D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Multithread, ID3D11Texture2D,
    ID3D11VideoContext, ID3D11VideoDevice, ID3D11VideoProcessor, ID3D11VideoProcessorEnumerator,
    ID3D11VideoProcessorInputView, ID3D11VideoProcessorOutputView, D3D11_BIND_RENDER_TARGET,
    D3D11_BIND_SHADER_RESOURCE, D3D11_BOX, D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
    D3D11_CREATE_DEVICE_VIDEO_SUPPORT, D3D11_MAPPED_SUBRESOURCE, D3D11_MAP_READ, D3D11_SDK_VERSION,
    D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT, D3D11_USAGE_STAGING,
    D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE, D3D11_VIDEO_PROCESSOR_COLOR_SPACE,
    D3D11_VIDEO_PROCESSOR_CONTENT_DESC, D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC,
    D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0, D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC,
    D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0, D3D11_VIDEO_PROCESSOR_STREAM,
    D3D11_VIDEO_USAGE_PLAYBACK_NORMAL, D3D11_VPIV_DIMENSION_TEXTURE2D,
    D3D11_VPOV_DIMENSION_TEXTURE2D,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_NV12, DXGI_SAMPLE_DESC,
};
use windows::Win32::Media::MediaFoundation::{
    IMFDXGIDeviceManager, MFCreateDXGIDeviceManager,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CropRect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogicalRegion {
    pub monitor_id: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub scale_factor: f64,
}

/// Converts logical UI region coordinates to clamped, even physical pixel bounds (min 64x64).
pub fn compute_physical_crop(
    region: &LogicalRegion,
    monitor_phys_w: u32,
    monitor_phys_h: u32,
) -> CropRect {
    let mw = (monitor_phys_w & !1).max(2);
    let mh = (monitor_phys_h & !1).max(2);
    let scale = if region.scale_factor.is_finite() && region.scale_factor > 0.0 {
        region.scale_factor
    } else {
        1.0
    };

    let min_w = 64u32.min(mw);
    let min_h = 64u32.min(mh);

    let raw_w = ((region.width.max(0.0) * scale).floor() as u32) & !1;
    let raw_h = ((region.height.max(0.0) * scale).floor() as u32) & !1;
    let width = raw_w.clamp(min_w, mw) & !1;
    let height = raw_h.clamp(min_h, mh) & !1;

    let raw_x = (region.x.max(0.0) * scale).round() as u32;
    let raw_y = (region.y.max(0.0) * scale).round() as u32;
    let x = raw_x.min(mw.saturating_sub(width));
    let y = raw_y.min(mh.saturating_sub(height));

    CropRect {
        x,
        y,
        width: width.max(2),
        height: height.max(2),
    }
}

/// Computes preview dimensions capped at `max_width`, preserving aspect ratio without upscaling.
pub fn compute_preview_dimensions(src_w: u32, src_h: u32, max_width: u32) -> (u32, u32) {
    let sw = src_w.max(2) as f64;
    let sh = src_h.max(2) as f64;
    let cap = max_width.max(2) as f64;
    let scale = (cap / sw).min(1.0);
    let out_w = ((sw * scale).floor() as u32 & !1).max(2);
    let out_h = ((sh * scale).floor() as u32 & !1).max(2);
    (out_w, out_h)
}

pub struct D3dContext {
    pub device: ID3D11Device,
    pub context: ID3D11DeviceContext,
    pub dxgi_manager: IMFDXGIDeviceManager,
    pub reset_token: u32,
    pub feature_level: D3D_FEATURE_LEVEL,
}

impl D3dContext {
    pub fn new() -> Result<Self> {
        let levels = [
            D3D_FEATURE_LEVEL_11_1,
            D3D_FEATURE_LEVEL_11_0,
            D3D_FEATURE_LEVEL_10_1,
            D3D_FEATURE_LEVEL_10_0,
        ];

        let mut device = None;
        let mut context = None;
        let mut feature_level = D3D_FEATURE_LEVEL_11_0;

        let create_res = unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                None,
                D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
                Some(&levels),
                D3D11_SDK_VERSION,
                Some(&mut device),
                Some(&mut feature_level),
                Some(&mut context),
            )
        };

        if create_res.is_err() {
            unsafe {
                D3D11CreateDevice(
                    None,
                    D3D_DRIVER_TYPE_HARDWARE,
                    None,
                    D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                    Some(&levels),
                    D3D11_SDK_VERSION,
                    Some(&mut device),
                    Some(&mut feature_level),
                    Some(&mut context),
                )?;
            }
        }

        let device = device.ok_or_else(windows::core::Error::from_win32)?;
        let context = context.ok_or_else(windows::core::Error::from_win32)?;

        let multithread: ID3D11Multithread = device.cast()?;
        unsafe {
            let _ = multithread.SetMultithreadProtected(true);
        }

        let mut reset_token: u32 = 0;
        let mut dxgi_manager = None;
        unsafe {
            MFCreateDXGIDeviceManager(&mut reset_token, &mut dxgi_manager)?;
        }
        let dxgi_manager = dxgi_manager.ok_or_else(windows::core::Error::from_win32)?;
        unsafe {
            dxgi_manager.ResetDevice(&device, reset_token)?;
        }

        Ok(Self {
            device,
            context,
            dxgi_manager,
            reset_token,
            feature_level,
        })
    }

    pub fn create_bgra_texture(&self, width: u32, height: u32) -> Result<ID3D11Texture2D> {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: width.max(1),
            Height: height.max(1),
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let mut tex = None;
        unsafe {
            self.device.CreateTexture2D(&desc, None, Some(&mut tex))?;
        }
        tex.ok_or_else(windows::core::Error::from_win32)
    }

    pub fn create_nv12_texture(&self, width: u32, height: u32) -> Result<ID3D11Texture2D> {
        // NV12 chroma subsampling requires even dimensions >= 2.
        let w = (width & !1).max(2);
        let h = (height & !1).max(2);
        let desc = D3D11_TEXTURE2D_DESC {
            Width: w,
            Height: h,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_NV12,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let mut tex = None;
        unsafe {
            self.device.CreateTexture2D(&desc, None, Some(&mut tex))?;
        }
        tex.ok_or_else(windows::core::Error::from_win32)
    }

    pub fn copy_subresource_region(
        &self,
        src: &ID3D11Texture2D,
        dst: &ID3D11Texture2D,
        rect: CropRect,
    ) {
        let src_box = D3D11_BOX {
            left: rect.x,
            top: rect.y,
            front: 0,
            right: rect.x + rect.width,
            bottom: rect.y + rect.height,
            back: 1,
        };
        unsafe {
            self.context
                .CopySubresourceRegion(dst, 0, 0, 0, 0, src, 0, Some(&src_box));
        }
    }
}

pub struct BgraToNv12Processor {
    video_device: ID3D11VideoDevice,
    video_context: ID3D11VideoContext,
    enumerator: ID3D11VideoProcessorEnumerator,
    processor: ID3D11VideoProcessor,
    pub in_size: (u32, u32),
    pub out_size: (u32, u32),
}

impl BgraToNv12Processor {
    pub fn new(
        d3d: &D3dContext,
        in_width: u32,
        in_height: u32,
        out_width: u32,
        out_height: u32,
    ) -> Result<Self> {
        let out_w = (out_width & !1).max(2);
        let out_h = (out_height & !1).max(2);

        let video_device: ID3D11VideoDevice = d3d.device.cast()?;
        let video_context: ID3D11VideoContext = d3d.context.cast()?;

        let content_desc = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
            InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
            InputWidth: in_width.max(1),
            InputHeight: in_height.max(1),
            OutputWidth: out_w,
            OutputHeight: out_h,
            Usage: D3D11_VIDEO_USAGE_PLAYBACK_NORMAL,
            ..Default::default()
        };

        let enumerator = unsafe { video_device.CreateVideoProcessorEnumerator(&content_desc)? };
        let processor = unsafe { video_device.CreateVideoProcessor(&enumerator, 0)? };

        let src_rect = RECT {
            left: 0,
            top: 0,
            right: in_width as i32,
            bottom: in_height as i32,
        };
        let dst_rect = RECT {
            left: 0,
            top: 0,
            right: out_w as i32,
            bottom: out_h as i32,
        };

        // Full-range RGB (BT.709) input -> studio-range YCbCr (BT.709) output.
        let in_cs = D3D11_VIDEO_PROCESSOR_COLOR_SPACE { _bitfield: 0 }; // Usage=0 (playback), RGB_Range=0 (full 0..255), YCbCr_Matrix=0 (BT.601 ignored for RGB)
        let out_cs = D3D11_VIDEO_PROCESSOR_COLOR_SPACE {
            _bitfield: 0b0000_0100, // YCbCr_Matrix=1 (BT.709), Nominal_Range=16..235
        };

        unsafe {
            video_context.VideoProcessorSetStreamFrameFormat(
                &processor,
                0,
                D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
            );
            video_context.VideoProcessorSetStreamSourceRect(&processor, 0, true, Some(&src_rect));
            video_context.VideoProcessorSetStreamDestRect(&processor, 0, true, Some(&dst_rect));
            video_context.VideoProcessorSetOutputTargetRect(&processor, true, Some(&dst_rect));
            video_context.VideoProcessorSetStreamColorSpace(&processor, 0, &in_cs);
            video_context.VideoProcessorSetOutputColorSpace(&processor, &out_cs);
        }

        Ok(Self {
            video_device,
            video_context,
            enumerator,
            processor,
            in_size: (in_width, in_height),
            out_size: (out_w, out_h),
        })
    }

    pub fn convert(&self, src_bgra: &ID3D11Texture2D, dst_nv12: &ID3D11Texture2D) -> Result<()> {
        let in_desc = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
            FourCC: 0,
            ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
            Anonymous: D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0::default(),
        };
        let mut in_view: Option<ID3D11VideoProcessorInputView> = None;
        unsafe {
            self.video_device.CreateVideoProcessorInputView(
                src_bgra,
                &self.enumerator,
                &in_desc,
                Some(&mut in_view),
            )?;
        }
        let in_view = in_view.ok_or_else(windows::core::Error::from_win32)?;

        let out_desc = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
            ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D,
            Anonymous: D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0::default(),
        };
        let mut out_view: Option<ID3D11VideoProcessorOutputView> = None;
        unsafe {
            self.video_device.CreateVideoProcessorOutputView(
                dst_nv12,
                &self.enumerator,
                &out_desc,
                Some(&mut out_view),
            )?;
        }
        let out_view = out_view.ok_or_else(windows::core::Error::from_win32)?;

        let stream = D3D11_VIDEO_PROCESSOR_STREAM {
            Enable: true.into(),
            OutputIndex: 0,
            InputFrameOrField: 0,
            PastFrames: 0,
            FutureFrames: 0,
            ppPastSurfaces: std::ptr::null_mut(),
            pInputSurface: std::mem::ManuallyDrop::new(Some(in_view)),
            ppFutureSurfaces: std::ptr::null_mut(),
            ppPastSurfacesRight: std::ptr::null_mut(),
            pInputSurfaceRight: std::mem::ManuallyDrop::new(None),
            ppFutureSurfacesRight: std::ptr::null_mut(),
        };

        let streams = [stream];
        let res = unsafe {
            self.video_context
                .VideoProcessorBlt(&self.processor, &out_view, 0, &streams)
        };
        // Release the ManuallyDrop reference explicitly to avoid leaking the COM input view.
        unsafe {
            let mut s = streams[0].pInputSurface.clone();
            std::mem::ManuallyDrop::drop(&mut s);
        }
        res
    }
}

/// GPU BGRA -> smaller BGRA downscaler with staging readback into packed RGB for JPEG encoding.
pub struct BgraDownscaler {
    video_device: ID3D11VideoDevice,
    video_context: ID3D11VideoContext,
    enumerator: ID3D11VideoProcessorEnumerator,
    processor: ID3D11VideoProcessor,
    out_gpu: ID3D11Texture2D,
    out_staging: ID3D11Texture2D,
    pub in_size: (u32, u32),
    pub out_size: (u32, u32),
}

impl BgraDownscaler {
    pub fn new(
        d3d: &D3dContext,
        in_width: u32,
        in_height: u32,
        out_width: u32,
        out_height: u32,
    ) -> Result<Self> {
        let in_w = in_width.max(2);
        let in_h = in_height.max(2);
        let out_w = (out_width & !1).max(2);
        let out_h = (out_height & !1).max(2);

        let video_device: ID3D11VideoDevice = d3d.device.cast()?;
        let video_context: ID3D11VideoContext = d3d.context.cast()?;

        let content_desc = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
            InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
            InputWidth: in_w,
            InputHeight: in_h,
            OutputWidth: out_w,
            OutputHeight: out_h,
            Usage: D3D11_VIDEO_USAGE_PLAYBACK_NORMAL,
            ..Default::default()
        };

        let enumerator = unsafe { video_device.CreateVideoProcessorEnumerator(&content_desc)? };
        let processor = unsafe { video_device.CreateVideoProcessor(&enumerator, 0)? };

        let src_rect = RECT {
            left: 0,
            top: 0,
            right: in_w as i32,
            bottom: in_h as i32,
        };
        let dst_rect = RECT {
            left: 0,
            top: 0,
            right: out_w as i32,
            bottom: out_h as i32,
        };

        let cs = D3D11_VIDEO_PROCESSOR_COLOR_SPACE { _bitfield: 0 };
        unsafe {
            video_context.VideoProcessorSetStreamFrameFormat(
                &processor,
                0,
                D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
            );
            video_context.VideoProcessorSetStreamSourceRect(&processor, 0, true, Some(&src_rect));
            video_context.VideoProcessorSetStreamDestRect(&processor, 0, true, Some(&dst_rect));
            video_context.VideoProcessorSetOutputTargetRect(&processor, true, Some(&dst_rect));
            video_context.VideoProcessorSetStreamColorSpace(&processor, 0, &cs);
            video_context.VideoProcessorSetOutputColorSpace(&processor, &cs);
        }

        let out_gpu = d3d.create_bgra_texture(out_w, out_h)?;
        let staging_desc = D3D11_TEXTURE2D_DESC {
            Width: out_w,
            Height: out_h,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            MiscFlags: 0,
        };
        let mut out_staging = None;
        unsafe {
            d3d.device
                .CreateTexture2D(&staging_desc, None, Some(&mut out_staging))?;
        }
        let out_staging = out_staging.ok_or_else(windows::core::Error::from_win32)?;

        Ok(Self {
            video_device,
            video_context,
            enumerator,
            processor,
            out_gpu,
            out_staging,
            in_size: (in_w, in_h),
            out_size: (out_w, out_h),
        })
    }

    pub fn downscale_to_rgb(
        &self,
        d3d: &D3dContext,
        src_bgra: &ID3D11Texture2D,
        rgb_out: &mut Vec<u8>,
    ) -> Result<(u32, u32)> {
        let in_desc = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
            FourCC: 0,
            ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
            Anonymous: D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0::default(),
        };
        let mut in_view: Option<ID3D11VideoProcessorInputView> = None;
        unsafe {
            self.video_device.CreateVideoProcessorInputView(
                src_bgra,
                &self.enumerator,
                &in_desc,
                Some(&mut in_view),
            )?;
        }
        let in_view = in_view.ok_or_else(windows::core::Error::from_win32)?;

        let out_desc = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
            ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D,
            Anonymous: D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0::default(),
        };
        let mut out_view: Option<ID3D11VideoProcessorOutputView> = None;
        unsafe {
            self.video_device.CreateVideoProcessorOutputView(
                &self.out_gpu,
                &self.enumerator,
                &out_desc,
                Some(&mut out_view),
            )?;
        }
        let out_view = out_view.ok_or_else(windows::core::Error::from_win32)?;

        let stream = D3D11_VIDEO_PROCESSOR_STREAM {
            Enable: true.into(),
            OutputIndex: 0,
            InputFrameOrField: 0,
            PastFrames: 0,
            FutureFrames: 0,
            ppPastSurfaces: std::ptr::null_mut(),
            pInputSurface: std::mem::ManuallyDrop::new(Some(in_view)),
            ppFutureSurfaces: std::ptr::null_mut(),
            ppPastSurfacesRight: std::ptr::null_mut(),
            pInputSurfaceRight: std::mem::ManuallyDrop::new(None),
            ppFutureSurfacesRight: std::ptr::null_mut(),
        };

        let streams = [stream];
        let blit_res = unsafe {
            self.video_context
                .VideoProcessorBlt(&self.processor, &out_view, 0, &streams)
        };
        unsafe {
            let mut s = streams[0].pInputSurface.clone();
            std::mem::ManuallyDrop::drop(&mut s);
        }
        blit_res?;

        unsafe {
            d3d.context.CopyResource(&self.out_staging, &self.out_gpu);
        }

        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        unsafe {
            d3d.context
                .Map(&self.out_staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
        }

        let (out_w, out_h) = self.out_size;
        let w = out_w as usize;
        let h = out_h as usize;
        rgb_out.clear();
        rgb_out.reserve(w * h * 3);

        let src_pitch = mapped.RowPitch as usize;
        let src_base = mapped.pData as *const u8;
        unsafe {
            for row in 0..h {
                let row_ptr = src_base.add(row * src_pitch);
                for col in 0..w {
                    let px = row_ptr.add(col * 4);
                    // BGRA -> RGB
                    rgb_out.push(*px.add(2));
                    rgb_out.push(*px.add(1));
                    rgb_out.push(*px);
                }
            }
            d3d.context.Unmap(&self.out_staging, 0);
        }

        Ok((out_w, out_h))
    }
}
