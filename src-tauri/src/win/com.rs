//! RAII guards for COM and WinRT apartment initialization on worker threads.

use windows::core::Result;
use windows::Win32::Foundation::{RPC_E_CHANGED_MODE, S_FALSE, S_OK};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
use windows::Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED};

/// RAII guard that initializes COM in the Multithreaded Apartment (MTA).
pub struct ComMtaGuard {
    should_uninit: bool,
}

impl ComMtaGuard {
    pub fn new() -> Result<Self> {
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if hr == S_OK || hr == S_FALSE {
            Ok(Self {
                should_uninit: true,
            })
        } else {
            Err(windows::core::Error::from_hresult(hr))
        }
    }

    /// Ensures COM is initialized on the calling thread, accepting an existing STA/MTA apartment.
    /// Returns `should_uninit = false` when the thread already belonged to a different apartment.
    pub fn ensure_any_apartment() -> Result<Self> {
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if hr == S_OK || hr == S_FALSE {
            Ok(Self {
                should_uninit: true,
            })
        } else if hr == RPC_E_CHANGED_MODE {
            Ok(Self {
                should_uninit: false,
            })
        } else {
            Err(windows::core::Error::from_hresult(hr))
        }
    }
}

impl Drop for ComMtaGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            unsafe {
                CoUninitialize();
            }
        }
    }
}

/// RAII guard that initializes WinRT in the Multithreaded Apartment (MTA).
pub struct WinRtMtaGuard {
    should_uninit: bool,
}

impl WinRtMtaGuard {
    pub fn new() -> Result<Self> {
        unsafe { RoInitialize(RO_INIT_MULTITHREADED)? };
        Ok(Self {
            should_uninit: true,
        })
    }
}

impl Drop for WinRtMtaGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            unsafe {
                RoUninitialize();
            }
        }
    }
}
