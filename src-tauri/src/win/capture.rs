//! Windows.Graphics.Capture (WGC) session for monitors and windows.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use windows::core::{Interface, Result};
use windows::Foundation::{EventRegistrationToken, TypedEventHandler};
use windows::Graphics::Capture::{
    Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession,
};
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Graphics::SizeInt32;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::IsWindow;
use windows::Win32::Graphics::Direct3D11::{
    ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D, D3D11_BIND_RENDER_TARGET,
    D3D11_BIND_SHADER_RESOURCE, D3D11_BOX, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::Graphics::Gdi::HMONITOR;
use windows::Win32::System::WinRT::Direct3D11::{
    CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess,
};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;

use super::d3d::{CropRect, D3dContext};

#[derive(Debug, Clone, Copy)]
pub enum CaptureTarget {
    Monitor(isize),
    Window(isize),
}

struct LatestFrame {
    texture: ID3D11Texture2D,
    width: u32,
    height: u32,
    frame_count: u64,
}

pub struct WgcCapture {
    target: CaptureTarget,
    item: GraphicsCaptureItem,
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    latest: Arc<Mutex<Option<LatestFrame>>>,
    closed: Arc<AtomicBool>,
    size: (u32, u32),
    frame_token: EventRegistrationToken,
    closed_token: EventRegistrationToken,
    stopped: bool,
}

fn create_winrt_device(device: &ID3D11Device) -> Result<IDirect3DDevice> {
    let dxgi_device: IDXGIDevice = device.cast()?;
    let inspectable = unsafe { CreateDirect3D11DeviceFromDXGIDevice(&dxgi_device)? };
    inspectable.cast()
}

fn create_capture_item(target: CaptureTarget) -> Result<GraphicsCaptureItem> {
    let interop = windows::core::factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
    match target {
        CaptureTarget::Monitor(hmon) => unsafe {
            interop.CreateForMonitor(HMONITOR(hmon as *mut core::ffi::c_void))
        },
        CaptureTarget::Window(hwnd) => unsafe {
            interop.CreateForWindow(HWND(hwnd as *mut core::ffi::c_void))
        },
    }
}

fn create_owned_bgra(device: &ID3D11Device, width: u32, height: u32) -> Result<ID3D11Texture2D> {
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
        device.CreateTexture2D(&desc, None, Some(&mut tex))?;
    }
    tex.ok_or_else(windows::core::Error::from_win32)
}

fn clamp_crop_to_frame(crop: CropRect, frame_w: u32, frame_h: u32) -> CropRect {
    let fw = (frame_w & !1).max(2);
    let fh = (frame_h & !1).max(2);
    let width = (crop.width & !1).clamp(2, fw);
    let height = (crop.height & !1).clamp(2, fh);
    let x = crop.x.min(fw.saturating_sub(width));
    let y = crop.y.min(fh.saturating_sub(height));
    CropRect {
        x,
        y,
        width,
        height,
    }
}

impl WgcCapture {
    pub fn new(d3d: &D3dContext, target: CaptureTarget, show_cursor: bool) -> Result<Self> {
        Self::new_with_crop(d3d, target, None, show_cursor)
    }

    pub fn new_with_crop(
        d3d: &D3dContext,
        target: CaptureTarget,
        crop: Option<CropRect>,
        show_cursor: bool,
    ) -> Result<Self> {
        let winrt_device = create_winrt_device(&d3d.device)?;
        let item = create_capture_item(target)?;
        let initial_size: SizeInt32 = item.Size()?;
        let init_w = initial_size.Width.max(1) as u32;
        let init_h = initial_size.Height.max(1) as u32;
        let effective_size = match crop {
            Some(c) => {
                let cc = clamp_crop_to_frame(c, init_w, init_h);
                (cc.width, cc.height)
            }
            None => (init_w, init_h),
        };

        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
            &winrt_device,
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            2,
            initial_size,
        )?;
        let session = pool.CreateCaptureSession(&item)?;
        let _ = session.SetIsCursorCaptureEnabled(show_cursor);

        let latest: Arc<Mutex<Option<LatestFrame>>> = Arc::new(Mutex::new(None));
        let closed = Arc::new(AtomicBool::new(false));

        let latest_cb = Arc::clone(&latest);
        let d3d_device: ID3D11Device = d3d.device.clone();
        let d3d_context: ID3D11DeviceContext = d3d.context.clone();
        let mut last_size = initial_size;

        let frame_token = pool.FrameArrived(&TypedEventHandler::new(
            move |sender: &Option<Direct3D11CaptureFramePool>, _| {
                let Some(pool) = sender else {
                    return Ok(());
                };
                let Ok(frame) = pool.TryGetNextFrame() else {
                    return Ok(());
                };

                let content_size = frame.ContentSize().unwrap_or(last_size);
                let frame_w = content_size.Width.max(1) as u32;
                let frame_h = content_size.Height.max(1) as u32;
                let clamped_crop = crop.map(|c| clamp_crop_to_frame(c, frame_w, frame_h));
                let (dst_w, dst_h) = match clamped_crop {
                    Some(c) => (c.width, c.height),
                    None => (frame_w, frame_h),
                };

                if let Ok(surface) = frame.Surface() {
                    if let Ok(access) = surface.cast::<IDirect3DDxgiInterfaceAccess>() {
                        if let Ok(src_tex) = unsafe { access.GetInterface::<ID3D11Texture2D>() } {
                            let mut guard = match latest_cb.lock() {
                                Ok(g) => g,
                                Err(p) => p.into_inner(),
                            };

                            let need_alloc = match guard.as_ref() {
                                Some(existing) => existing.width != dst_w || existing.height != dst_h,
                                None => true,
                            };

                            let copy_into = |dst: &ID3D11Texture2D| unsafe {
                                if let Some(c) = clamped_crop {
                                    let src_box = D3D11_BOX {
                                        left: c.x,
                                        top: c.y,
                                        front: 0,
                                        right: c.x + c.width,
                                        bottom: c.y + c.height,
                                        back: 1,
                                    };
                                    d3d_context.CopySubresourceRegion(
                                        dst,
                                        0,
                                        0,
                                        0,
                                        0,
                                        &src_tex,
                                        0,
                                        Some(&src_box),
                                    );
                                } else {
                                    d3d_context.CopyResource(dst, &src_tex);
                                }
                            };

                            if need_alloc {
                                if let Ok(new_tex) = create_owned_bgra(&d3d_device, dst_w, dst_h) {
                                    let prev_count =
                                        guard.as_ref().map(|f| f.frame_count).unwrap_or(0);
                                    copy_into(&new_tex);
                                    *guard = Some(LatestFrame {
                                        texture: new_tex,
                                        width: dst_w,
                                        height: dst_h,
                                        frame_count: prev_count + 1,
                                    });
                                }
                            } else if let Some(existing) = guard.as_mut() {
                                copy_into(&existing.texture);
                                existing.frame_count += 1;
                            }
                        }
                    }
                }

                // Always release the WGC frame promptly so the 2-slot pool never starves.
                let _ = frame.Close();

                if content_size.Width != last_size.Width || content_size.Height != last_size.Height
                {
                    last_size = content_size;
                    if let Ok(recreate_dev) = create_winrt_device(&d3d_device) {
                        let _ = pool.Recreate(
                            &recreate_dev,
                            DirectXPixelFormat::B8G8R8A8UIntNormalized,
                            2,
                            content_size,
                        );
                    }
                }

                Ok(())
            },
        ))?;

        let closed_cb = Arc::clone(&closed);
        let closed_token = item.Closed(&TypedEventHandler::new(move |_, _| {
            closed_cb.store(true, Ordering::SeqCst);
            Ok(())
        }))?;

        Ok(Self {
            target,
            item,
            pool,
            session,
            latest,
            closed,
            size: effective_size,
            frame_token,
            closed_token,
            stopped: false,
        })
    }

    pub fn start(&self) -> Result<()> {
        self.session.StartCapture()
    }

    pub fn latest_frame(&self) -> Option<(ID3D11Texture2D, u32, u32, u64)> {
        let guard = match self.latest.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        guard
            .as_ref()
            .map(|f| (f.texture.clone(), f.width, f.height, f.frame_count))
    }

    pub fn is_closed(&self) -> bool {
        if self.closed.load(Ordering::SeqCst) {
            return true;
        }
        if let CaptureTarget::Window(hwnd) = self.target {
            if !unsafe { IsWindow(HWND(hwnd as *mut core::ffi::c_void)).as_bool() } {
                return true;
            }
        }
        false
    }

    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    pub fn stop(&mut self) {
        if self.stopped {
            return;
        }
        self.stopped = true;
        let _ = self.pool.RemoveFrameArrived(self.frame_token);
        let _ = self.item.RemoveClosed(self.closed_token);
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}

impl Drop for WgcCapture {
    fn drop(&mut self) {
        self.stop();
    }
}
