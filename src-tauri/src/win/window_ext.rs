//! Window chrome helpers: DWM immersive dark titlebar and capture exclusion.

use windows::core::Result;
use windows::Win32::Foundation::{BOOL, HWND};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};
use windows::Win32::UI::WindowsAndMessaging::{SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE};

/// Enables dark mode for the native Win32 titlebar (`DWMWA_USE_IMMERSIVE_DARK_MODE = 20`).
pub fn apply_dark_titlebar(hwnd: isize) -> Result<()> {
    let hwnd = HWND(hwnd as *mut core::ffi::c_void);
    let enabled = BOOL(1);
    unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&enabled as *const BOOL).cast(),
            std::mem::size_of::<BOOL>() as u32,
        )
    }
}

/// Excludes a window (e.g. the mini floating control bar) from screen capture (`WDA_EXCLUDEFROMCAPTURE = 0x11`).
pub fn exclude_from_capture(hwnd: isize) -> Result<()> {
    let hwnd = HWND(hwnd as *mut core::ffi::c_void);
    unsafe { SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE) }
}
