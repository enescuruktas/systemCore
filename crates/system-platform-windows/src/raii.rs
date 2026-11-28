use system_core::{Result, SystemCoreError};
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    HDEVINFO, SetupDiDestroyDeviceInfoList,
};
use windows::Win32::Devices::HumanInterfaceDevice::{HidD_FreePreparsedData, PHIDP_PREPARSED_DATA};
use windows::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE, RPC_E_CHANGED_MODE};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};

/// RAII wrapper around a Win32 `HANDLE` that closes it automatically on drop.
#[derive(Debug)]
pub struct SafeHandle(HANDLE);

// SAFETY: Win32 file/event handles are kernel object handles safe to transfer across threads.
unsafe impl Send for SafeHandle {}

impl SafeHandle {
    pub fn new(handle: HANDLE) -> Result<Self> {
        if handle.is_invalid() || handle == INVALID_HANDLE_VALUE || handle.0.is_null() {
            return Err(SystemCoreError::PlatformError {
                operation: "SafeHandle::new".to_string(),
                detail: "Received invalid or null Win32 HANDLE".to_string(),
            });
        }
        Ok(Self(handle))
    }

    pub fn raw(&self) -> HANDLE {
        self.0
    }
}

impl Drop for SafeHandle {
    fn drop(&mut self) {
        if !self.0.is_invalid() && !self.0.0.is_null() {
            // SAFETY: `self.0` is an owned valid Win32 HANDLE not previously closed.
            let _ = unsafe { CloseHandle(self.0) };
        }
    }
}

/// RAII wrapper around a SetupAPI `HDEVINFO` device information set.
#[derive(Debug)]
pub struct DeviceInfoSet(HDEVINFO);

impl DeviceInfoSet {
    pub fn new(set: HDEVINFO) -> Result<Self> {
        if set.is_invalid() {
            return Err(SystemCoreError::PlatformError {
                operation: "SetupDiGetClassDevsW".to_string(),
                detail: "Received INVALID_HANDLE_VALUE for HDEVINFO".to_string(),
            });
        }
        Ok(Self(set))
    }

    pub fn raw(&self) -> HDEVINFO {
        self.0
    }
}

impl Drop for DeviceInfoSet {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: `self.0` is an owned valid HDEVINFO returned by SetupDiGetClassDevsW.
            let _ = unsafe { SetupDiDestroyDeviceInfoList(self.0) };
        }
    }
}

/// RAII wrapper around `PHIDP_PREPARSED_DATA` allocated by `HidD_GetPreparsedData`.
#[derive(Debug)]
pub struct PreparsedData(PHIDP_PREPARSED_DATA);

impl PreparsedData {
    pub fn new(ptr: PHIDP_PREPARSED_DATA) -> Result<Self> {
        if ptr.0 == 0 {
            return Err(SystemCoreError::PlatformError {
                operation: "HidD_GetPreparsedData".to_string(),
                detail: "Received null PHIDP_PREPARSED_DATA".to_string(),
            });
        }
        Ok(Self(ptr))
    }

    pub fn raw(&self) -> PHIDP_PREPARSED_DATA {
        self.0
    }
}

impl Drop for PreparsedData {
    fn drop(&mut self) {
        if self.0.0 != 0 {
            // SAFETY: `self.0` was allocated by `HidD_GetPreparsedData` and is freed exactly once.
            let _ = unsafe { HidD_FreePreparsedData(self.0) };
        }
    }
}

/// RAII guard for COM initialization on the current thread.
pub struct ComGuard {
    should_uninitialize: bool,
}

impl ComGuard {
    pub fn init_multithreaded() -> Result<Self> {
        // SAFETY: Standard COM apartment initialization for the calling thread.
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if hr.is_ok() {
            Ok(Self {
                should_uninitialize: true,
            })
        } else if hr == RPC_E_CHANGED_MODE {
            // Thread already initialized COM in another apartment mode; do not uninitialize it.
            Ok(Self {
                should_uninitialize: false,
            })
        } else {
            Err(SystemCoreError::PlatformError {
                operation: "CoInitializeEx".to_string(),
                detail: format!("HRESULT 0x{:08X}", hr.0 as u32),
            })
        }
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.should_uninitialize {
            // SAFETY: Matches a successful `CoInitializeEx` on the same thread.
            unsafe { CoUninitialize() };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raii_guards_reject_invalid_and_null_native_handles() {
        assert!(SafeHandle::new(INVALID_HANDLE_VALUE).is_err());
        assert!(SafeHandle::new(HANDLE(std::ptr::null_mut())).is_err());
        assert!(DeviceInfoSet::new(HDEVINFO(-1)).is_err());
        assert!(PreparsedData::new(PHIDP_PREPARSED_DATA(0)).is_err());
    }
}
