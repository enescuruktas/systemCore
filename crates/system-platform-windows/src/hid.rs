use crate::raii::{PreparsedData, SafeHandle};
use std::collections::BTreeSet;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use system_core::{DescriptorSource, HidInterfaceInfo, HidReportKind, Result, SystemCoreError};
use windows::Win32::Devices::HumanInterfaceDevice::{
    HIDD_ATTRIBUTES, HIDP_BUTTON_CAPS, HIDP_CAPS, HIDP_STATUS_SUCCESS, HIDP_VALUE_CAPS,
    HidD_GetAttributes, HidD_GetFeature, HidD_GetInputReport, HidD_GetManufacturerString,
    HidD_GetPreparsedData, HidD_GetProductString, HidD_GetSerialNumberString, HidD_SetFeature,
    HidP_Feature, HidP_GetButtonCaps, HidP_GetCaps, HidP_GetValueCaps, HidP_Input, HidP_Output,
    PHIDP_PREPARSED_DATA,
};
use windows::Win32::Foundation::{
    ERROR_ACCESS_DENIED, ERROR_DEVICE_NOT_CONNECTED, ERROR_GEN_FAILURE, ERROR_IO_PENDING,
    ERROR_OPERATION_ABORTED, ERROR_SHARING_VIOLATION, GENERIC_READ, GENERIC_WRITE, GetLastError,
    WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_FLAG_OVERLAPPED, FILE_SHARE_READ, FILE_SHARE_WRITE,
    OPEN_EXISTING, ReadFile, WriteFile,
};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
use windows::core::PCWSTR;

/// Discovered Report ID summary derived from Win32 `HidP_GetButtonCaps` / `HidP_GetValueCaps`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HidReportIdDescriptor {
    pub kind: HidReportKind,
    pub report_ids: Vec<u8>,
}

/// Complete Win32 native HID metadata obtained from a query-only handle.
#[derive(Debug, Clone)]
pub struct HidNativeMetadata {
    pub vid: u16,
    pub pid: u16,
    pub version_number: u16,
    pub manufacturer: Option<String>,
    pub product: Option<String>,
    pub serial_number: Option<String>,
    pub interface_info: HidInterfaceInfo,
    pub report_ids: Vec<HidReportIdDescriptor>,
}

/// Inspects a Windows HID device interface path using a query-only handle (`dwDesiredAccess = 0`).
///
/// Using zero desired access allows read-only inspection of attributes and preparsed
/// capabilities even on keyboards, mice, and exclusive system HID collections.
pub fn inspect_hid_device_path(
    device_path: &str,
    interface_number: Option<i32>,
) -> Result<HidNativeMetadata> {
    let handle = open_hid_handle(device_path, 0, false)?;
    query_handle_metadata(&handle, interface_number)
}

/// Active native Win32 HID device handle supporting overlapped I/O with timeout and cancellation.
pub struct Win32HidDevice {
    device_path: String,
    handle: SafeHandle,
    metadata: HidNativeMetadata,
    can_read: bool,
    can_write: bool,
}

impl Win32HidDevice {
    /// Opens a HID interface for overlapped I/O (`GENERIC_READ | GENERIC_WRITE`,
    /// falling back to `GENERIC_READ` if write access is denied).
    pub fn open(device_path: &str, interface_number: Option<i32>) -> Result<Self> {
        let (handle, can_write) =
            match open_hid_handle(device_path, GENERIC_READ.0 | GENERIC_WRITE.0, true) {
                Ok(h) => (h, true),
                Err(SystemCoreError::AccessDenied(_)) => {
                    let h = open_hid_handle(device_path, GENERIC_READ.0, true)?;
                    (h, false)
                }
                Err(err) => return Err(err),
            };

        let metadata = query_handle_metadata(&handle, interface_number)?;
        Ok(Self {
            device_path: device_path.to_string(),
            handle,
            metadata,
            can_read: true,
            can_write,
        })
    }

    /// Opens a HID interface strictly in read-only streaming mode (`GENERIC_READ`, `can_write = false`).
    pub fn open_read_only(device_path: &str, interface_number: Option<i32>) -> Result<Self> {
        let handle = open_hid_handle(device_path, GENERIC_READ.0, true)?;
        let metadata = query_handle_metadata(&handle, interface_number)?;
        Ok(Self {
            device_path: device_path.to_string(),
            handle,
            metadata,
            can_read: true,
            can_write: false,
        })
    }

    /// Opens a HID interface with `dwDesiredAccess = 0` for `HidD_GetInputReport` /
    /// `HidD_GetFeature` control transfers when streaming read handles are exclusively locked.
    pub fn open_query_only(device_path: &str, interface_number: Option<i32>) -> Result<Self> {
        let handle = open_hid_handle(device_path, 0, false)?;
        let metadata = query_handle_metadata(&handle, interface_number)?;
        Ok(Self {
            device_path: device_path.to_string(),
            handle,
            metadata,
            can_read: false,
            can_write: false,
        })
    }

    pub fn device_path(&self) -> &str {
        &self.device_path
    }

    pub fn metadata(&self) -> &HidNativeMetadata {
        &self.metadata
    }

    pub fn can_read(&self) -> bool {
        self.can_read
    }

    pub fn can_write(&self) -> bool {
        self.can_write
    }

    /// Performs an overlapped HID input read with explicit timeout and cancellation.
    ///
    /// Returns `Ok(None)` on timeout, `Ok(Some(bytes))` on data, or structured
    /// `Disconnected` / `Cancelled` / `AccessDenied` errors.
    pub fn read_input_overlapped(
        &self,
        timeout: Duration,
        cancel: &AtomicBool,
    ) -> Result<Option<Vec<u8>>> {
        if !self.can_read {
            return Err(SystemCoreError::AccessDenied(
                "HID handle was opened in query-only mode without overlapped read permission"
                    .to_string(),
            ));
        }
        if cancel.load(Ordering::Relaxed) {
            return Err(SystemCoreError::Cancelled(
                "Read cancelled before issuing Win32 ReadFile".to_string(),
            ));
        }

        let buf_len = usize::from(self.metadata.interface_info.input_report_byte_length);
        if buf_len == 0 {
            return Err(SystemCoreError::UnsupportedCapability {
                capability: "hid_report_read".to_string(),
                reason: "InputReportByteLength is 0".to_string(),
            });
        }

        // SAFETY: Creating an unnamed manual-reset Win32 event for overlapped I/O.
        let event_raw =
            unsafe { CreateEventW(None, true, false, PCWSTR::null()) }.map_err(|e| {
                SystemCoreError::PlatformError {
                    operation: "CreateEventW".to_string(),
                    detail: e.to_string(),
                }
            })?;
        let event = SafeHandle::new(event_raw)?;

        let mut buffer = vec![0u8; buf_len];
        let mut overlapped = OVERLAPPED {
            hEvent: event.raw(),
            ..Default::default()
        };
        let mut bytes_read: u32 = 0;

        // SAFETY: `buffer` and `overlapped` stay alive until the I/O completes or is explicitly
        // cancelled and waited on via `GetOverlappedResult(..., true)`. Passing `None` for
        // `lpNumberOfBytesRead` follows MSDN overlapped ReadFile guidance.
        let read_res = unsafe {
            ReadFile(
                self.handle.raw(),
                Some(&mut buffer),
                None,
                Some(&mut overlapped),
            )
        };

        if read_res.is_ok() {
            // SAFETY: Overlapped read completed synchronously; query transferred byte count.
            unsafe { GetOverlappedResult(self.handle.raw(), &overlapped, &mut bytes_read, false) }
                .map_err(|_| {
                    let err = unsafe { GetLastError() };
                    map_win32_error("GetOverlappedResult(ReadFile)", err)
                })?;
            buffer.truncate(bytes_read as usize);
            return Ok(Some(buffer));
        }

        // SAFETY: Reading Win32 last error immediately after ReadFile failure.
        let last_err = unsafe { GetLastError() };
        if last_err != ERROR_IO_PENDING {
            return Err(map_win32_error("ReadFile", last_err));
        }

        let deadline = Instant::now() + timeout;
        loop {
            if cancel.load(Ordering::Relaxed) {
                cancel_and_drain(self.handle.raw(), &overlapped);
                return Err(SystemCoreError::Cancelled(
                    "Overlapped HID read cancelled".to_string(),
                ));
            }

            let now = Instant::now();
            if now >= deadline {
                cancel_and_drain(self.handle.raw(), &overlapped);
                return Ok(None);
            }

            let remaining = deadline.saturating_duration_since(now);
            let slice_ms = (remaining.as_millis().min(50) as u32).max(1);

            // SAFETY: Waiting on valid event handle for bounded slice.
            let wait = unsafe { WaitForSingleObject(event.raw(), slice_ms) };
            if wait == WAIT_OBJECT_0 {
                // SAFETY: Event is signaled; `GetOverlappedResult` retrieves final byte count.
                let ov_res = unsafe {
                    GetOverlappedResult(self.handle.raw(), &overlapped, &mut bytes_read, false)
                };
                return match ov_res {
                    Ok(()) => {
                        buffer.truncate(bytes_read as usize);
                        Ok(Some(buffer))
                    }
                    Err(_) => {
                        // SAFETY: Reading thread-local Win32 error.
                        let err = unsafe { GetLastError() };
                        Err(map_win32_error("GetOverlappedResult(ReadFile)", err))
                    }
                };
            } else if wait == WAIT_TIMEOUT {
                continue;
            } else {
                cancel_and_drain(self.handle.raw(), &overlapped);
                // SAFETY: Reading thread-local Win32 error.
                let err = unsafe { GetLastError() };
                return Err(map_win32_error("WaitForSingleObject", err));
            }
        }
    }

    /// Issues `HidD_GetInputReport` for the specified `report_id` and `report_length`.
    ///
    /// Windows `hidclass.sys` requires the caller buffer to be at least `caps.InputReportByteLength`
    /// even when querying a shorter Report ID on a multi-report interface; we satisfy that invariant
    /// while returning the exact Windows buffer so callers can analyze tail zero-padding explicitly.
    pub fn get_input_report(&self, report_id: u8, report_length: usize) -> Result<Vec<u8>> {
        if report_length == 0 {
            return Err(SystemCoreError::InvalidArgument(
                "Input report length must be at least 1 byte".to_string(),
            ));
        }
        let min_win_len = usize::from(self.metadata.interface_info.input_report_byte_length);
        let alloc_len = report_length.max(min_win_len);
        let mut buf = vec![0u8; alloc_len];
        buf[0] = report_id;

        // SAFETY: `buf` is valid for `buf.len()` bytes and begins with `report_id`.
        let ok = unsafe {
            HidD_GetInputReport(
                self.handle.raw(),
                buf.as_mut_ptr() as *mut c_void,
                buf.len() as u32,
            )
        };

        if ok {
            Ok(buf)
        } else {
            // SAFETY: Reading thread-local Win32 error.
            let err = unsafe { GetLastError() };
            Err(map_control_transfer_error(
                &format!("HidD_GetInputReport(id=0x{report_id:02X}, len={alloc_len})"),
                err,
            ))
        }
    }

    /// Issues `HidD_GetFeature` for the specified `report_id` and `report_length`.
    pub fn get_feature_report(&self, report_id: u8, report_length: usize) -> Result<Vec<u8>> {
        if report_length == 0 {
            return Err(SystemCoreError::InvalidArgument(
                "Feature report length must be at least 1 byte".to_string(),
            ));
        }
        let min_win_len = usize::from(self.metadata.interface_info.feature_report_byte_length);
        let alloc_len = report_length.max(min_win_len);
        let mut buf = vec![0u8; alloc_len];
        buf[0] = report_id;

        // SAFETY: `buf` is valid for `buf.len()` bytes and begins with `report_id`.
        let ok = unsafe {
            HidD_GetFeature(
                self.handle.raw(),
                buf.as_mut_ptr() as *mut c_void,
                buf.len() as u32,
            )
        };

        if ok {
            Ok(buf)
        } else {
            // SAFETY: Reading thread-local Win32 error.
            let err = unsafe { GetLastError() };
            Err(map_control_transfer_error(
                &format!("HidD_GetFeature(id=0x{report_id:02X}, len={alloc_len})"),
                err,
            ))
        }
    }

    /// Sends an HID Feature report via `HidD_SetFeature`.
    ///
    /// Enforces `can_write`, non-zero declared `FeatureReportByteLength`, and an exact
    /// buffer length match to prevent silent driver truncation or out-of-bounds reads.
    pub fn set_feature_report(&self, data: &[u8]) -> Result<()> {
        if data.is_empty() {
            return Err(SystemCoreError::InvalidArgument(
                "Feature report buffer must contain at least 1 byte (Report ID)".to_string(),
            ));
        }
        if !self.can_write {
            return Err(SystemCoreError::AccessDenied(
                "HID handle was opened read-only without feature write permission".to_string(),
            ));
        }
        let expected_len = usize::from(self.metadata.interface_info.feature_report_byte_length);
        if expected_len == 0 {
            return Err(SystemCoreError::UnsupportedCapability {
                capability: "hid_feature_report".to_string(),
                reason: "FeatureReportByteLength is 0".to_string(),
            });
        }
        if data.len() != expected_len {
            return Err(SystemCoreError::InvalidArgument(format!(
                "Feature report length mismatch: expected exactly {expected_len} bytes, got {} bytes",
                data.len()
            )));
        }
        let Ok(len_u32) = u32::try_from(data.len()) else {
            return Err(SystemCoreError::InvalidArgument(
                "Feature report buffer exceeds u32 Win32 length bound".to_string(),
            ));
        };

        // SAFETY: `self.handle` is a valid open Win32 HID handle with write access, `data` is
        // non-empty and valid for `len_u32` readable bytes for the synchronous duration of
        // `HidD_SetFeature`.
        let ok =
            unsafe { HidD_SetFeature(self.handle.raw(), data.as_ptr() as *const c_void, len_u32) };

        if ok {
            Ok(())
        } else {
            // SAFETY: Reading thread-local Win32 error.
            let err = unsafe { GetLastError() };
            Err(map_control_transfer_error(
                &format!("HidD_SetFeature(id=0x{:02X}, len={})", data[0], data.len()),
                err,
            ))
        }
    }

    /// Writes an HID Output report using overlapped I/O with a bounded 2-second timeout.
    pub fn write_output_report(&self, data: &[u8]) -> Result<usize> {
        if data.is_empty() {
            return Err(SystemCoreError::InvalidArgument(
                "Output report buffer must contain at least 1 byte (Report ID)".to_string(),
            ));
        }
        if !self.can_write {
            return Err(SystemCoreError::AccessDenied(
                "HID handle was opened without write permission".to_string(),
            ));
        }

        // SAFETY: Creating unnamed manual-reset event for overlapped WriteFile.
        let event_raw =
            unsafe { CreateEventW(None, true, false, PCWSTR::null()) }.map_err(|e| {
                SystemCoreError::PlatformError {
                    operation: "CreateEventW".to_string(),
                    detail: e.to_string(),
                }
            })?;
        let event = SafeHandle::new(event_raw)?;

        let mut overlapped = OVERLAPPED {
            hEvent: event.raw(),
            ..Default::default()
        };
        let mut bytes_written: u32 = 0;

        // SAFETY: `data` and `overlapped` remain alive until completion or cancellation.
        // Passing `None` for `lpNumberOfBytesWritten` follows MSDN overlapped WriteFile guidance.
        let write_res =
            unsafe { WriteFile(self.handle.raw(), Some(data), None, Some(&mut overlapped)) };

        if write_res.is_ok() {
            // SAFETY: Overlapped write completed synchronously; query exact byte count.
            unsafe {
                GetOverlappedResult(self.handle.raw(), &overlapped, &mut bytes_written, false)
            }
            .map_err(|_| {
                let err = unsafe { GetLastError() };
                map_win32_error("GetOverlappedResult(WriteFile)", err)
            })?;
            return Ok(bytes_written as usize);
        }

        // SAFETY: Reading thread-local Win32 error.
        let last_err = unsafe { GetLastError() };
        if last_err != ERROR_IO_PENDING {
            return Err(map_win32_error("WriteFile", last_err));
        }

        // SAFETY: Bounded 2000ms wait on valid event handle.
        let wait = unsafe { WaitForSingleObject(event.raw(), 2000) };
        if wait == WAIT_OBJECT_0 {
            // SAFETY: Retrieving completed overlapped write length.
            let ov_res = unsafe {
                GetOverlappedResult(self.handle.raw(), &overlapped, &mut bytes_written, false)
            };
            match ov_res {
                Ok(()) => Ok(bytes_written as usize),
                Err(_) => {
                    // SAFETY: Reading thread-local Win32 error.
                    let err = unsafe { GetLastError() };
                    Err(map_win32_error("GetOverlappedResult(WriteFile)", err))
                }
            }
        } else {
            cancel_and_drain(self.handle.raw(), &overlapped);
            Err(SystemCoreError::Timeout {
                timeout_ms: 2000,
                context: "Win32 HID WriteFile".to_string(),
            })
        }
    }
}

fn cancel_and_drain(handle: windows::Win32::Foundation::HANDLE, overlapped: &OVERLAPPED) {
    // SAFETY: Cancels the specific pending overlapped request and waits until the kernel
    // finishes touching `overlapped` and the caller's stack/heap buffer before returning.
    unsafe {
        let _ = CancelIoEx(handle, Some(overlapped));
        let mut transferred: u32 = 0;
        let _ = GetOverlappedResult(handle, overlapped, &mut transferred, true);
    }
}

fn open_hid_handle(device_path: &str, desired_access: u32, overlapped: bool) -> Result<SafeHandle> {
    let mut wide: Vec<u16> = device_path.encode_utf16().collect();
    wide.push(0);

    let flags = if overlapped {
        FILE_FLAG_OVERLAPPED
    } else {
        FILE_ATTRIBUTE_NORMAL
    };

    // SAFETY: `wide` is null-terminated UTF-16; standard Win32 CreateFileW call.
    let res = unsafe {
        CreateFileW(
            PCWSTR::from_raw(wide.as_ptr()),
            desired_access,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            flags,
            None,
        )
    };

    match res {
        Ok(h) => SafeHandle::new(h),
        Err(_) => {
            // SAFETY: Reading thread-local Win32 error.
            let err = unsafe { GetLastError() };
            Err(map_win32_error("CreateFileW(HID)", err))
        }
    }
}

fn query_handle_metadata(
    handle: &SafeHandle,
    interface_number: Option<i32>,
) -> Result<HidNativeMetadata> {
    let mut attrs = HIDD_ATTRIBUTES {
        Size: std::mem::size_of::<HIDD_ATTRIBUTES>() as u32,
        ..Default::default()
    };

    // SAFETY: `handle` is valid and `attrs.Size` is initialized.
    if !unsafe { HidD_GetAttributes(handle.raw(), &mut attrs) } {
        // SAFETY: Reading thread-local Win32 error.
        let err = unsafe { GetLastError() };
        return Err(map_win32_error("HidD_GetAttributes", err));
    }

    let manufacturer = read_hid_string(handle, HidStringKind::Manufacturer);
    let product = read_hid_string(handle, HidStringKind::Product);
    let serial_number = read_hid_string(handle, HidStringKind::SerialNumber);

    let mut raw_preparsed = PHIDP_PREPARSED_DATA(0);
    // SAFETY: `HidD_GetPreparsedData` allocates preparsed data owned by us.
    let has_preparsed = unsafe { HidD_GetPreparsedData(handle.raw(), &mut raw_preparsed) };

    let mut interface_info = HidInterfaceInfo {
        interface_number,
        descriptor_source: Some(DescriptorSource::Unavailable),
        ..Default::default()
    };
    let mut report_ids = Vec::new();

    if has_preparsed && let Ok(preparsed) = PreparsedData::new(raw_preparsed) {
        let mut caps = HIDP_CAPS::default();
        // SAFETY: `preparsed` is valid for the duration of this scope.
        let status = unsafe { HidP_GetCaps(preparsed.raw(), &mut caps) };
        if status == HIDP_STATUS_SUCCESS {
            interface_info = HidInterfaceInfo {
                usage_page: caps.UsagePage,
                usage: caps.Usage,
                interface_number,
                input_report_byte_length: caps.InputReportByteLength,
                output_report_byte_length: caps.OutputReportByteLength,
                feature_report_byte_length: caps.FeatureReportByteLength,
                number_input_button_caps: caps.NumberInputButtonCaps,
                number_input_value_caps: caps.NumberInputValueCaps,
                number_output_button_caps: caps.NumberOutputButtonCaps,
                number_output_value_caps: caps.NumberOutputValueCaps,
                number_feature_button_caps: caps.NumberFeatureButtonCaps,
                number_feature_value_caps: caps.NumberFeatureValueCaps,
                descriptor_source: Some(DescriptorSource::WindowsPreparsedCapsOnly),
            };

            report_ids = collect_report_ids(&preparsed, &caps);
        }
    }

    Ok(HidNativeMetadata {
        vid: attrs.VendorID,
        pid: attrs.ProductID,
        version_number: attrs.VersionNumber,
        manufacturer,
        product,
        serial_number,
        interface_info,
        report_ids,
    })
}

fn collect_report_ids(preparsed: &PreparsedData, caps: &HIDP_CAPS) -> Vec<HidReportIdDescriptor> {
    let mut results = Vec::new();

    let kinds = [
        (
            HidReportKind::Input,
            HidP_Input,
            caps.NumberInputButtonCaps,
            caps.NumberInputValueCaps,
        ),
        (
            HidReportKind::Output,
            HidP_Output,
            caps.NumberOutputButtonCaps,
            caps.NumberOutputValueCaps,
        ),
        (
            HidReportKind::Feature,
            HidP_Feature,
            caps.NumberFeatureButtonCaps,
            caps.NumberFeatureValueCaps,
        ),
    ];

    for (kind, report_type, btn_count, val_count) in kinds {
        let mut ids = BTreeSet::new();

        if btn_count > 0 {
            let mut len = btn_count;
            let mut btns = vec![HIDP_BUTTON_CAPS::default(); usize::from(btn_count)];
            // SAFETY: `btns` has capacity `btn_count` and `preparsed` is valid.
            let status = unsafe {
                HidP_GetButtonCaps(report_type, btns.as_mut_ptr(), &mut len, preparsed.raw())
            };
            if status == HIDP_STATUS_SUCCESS {
                for b in btns.iter().take(usize::from(len)) {
                    ids.insert(b.ReportID);
                }
            }
        }

        if val_count > 0 {
            let mut len = val_count;
            let mut vals = vec![HIDP_VALUE_CAPS::default(); usize::from(val_count)];
            // SAFETY: `vals` has capacity `val_count` and `preparsed` is valid.
            let status = unsafe {
                HidP_GetValueCaps(report_type, vals.as_mut_ptr(), &mut len, preparsed.raw())
            };
            if status == HIDP_STATUS_SUCCESS {
                for v in vals.iter().take(usize::from(len)) {
                    ids.insert(v.ReportID);
                }
            }
        }

        if !ids.is_empty() {
            results.push(HidReportIdDescriptor {
                kind,
                report_ids: ids.into_iter().collect(),
            });
        }
    }

    results
}

enum HidStringKind {
    Manufacturer,
    Product,
    SerialNumber,
}

fn read_hid_string(handle: &SafeHandle, kind: HidStringKind) -> Option<String> {
    let mut wide = vec![0u16; 256];
    let byte_len = (wide.len() * 2) as u32;

    // SAFETY: `wide` is valid writable UTF-16 buffer of `byte_len` bytes.
    let ok = unsafe {
        match kind {
            HidStringKind::Manufacturer => {
                HidD_GetManufacturerString(handle.raw(), wide.as_mut_ptr() as *mut c_void, byte_len)
            }
            HidStringKind::Product => {
                HidD_GetProductString(handle.raw(), wide.as_mut_ptr() as *mut c_void, byte_len)
            }
            HidStringKind::SerialNumber => {
                HidD_GetSerialNumberString(handle.raw(), wide.as_mut_ptr() as *mut c_void, byte_len)
            }
        }
    };

    if !ok {
        return None;
    }

    let nul_pos = wide.iter().position(|&c| c == 0).unwrap_or(wide.len());
    let s = String::from_utf16_lossy(&wide[..nul_pos])
        .trim()
        .to_string();
    if s.is_empty() { None } else { Some(s) }
}

fn map_control_transfer_error(
    operation: &str,
    err: windows::Win32::Foundation::WIN32_ERROR,
) -> SystemCoreError {
    // On USB HID control transfers (`HidD_GetInputReport` / `HidD_GetFeature`), Win32 error 31
    // (`ERROR_GEN_FAILURE`) indicates the device STALLed or rejected the GET_REPORT request rather
    // than physically disconnecting.
    if err == ERROR_GEN_FAILURE {
        SystemCoreError::UnsupportedCapability {
            capability: operation.to_string(),
            reason: "Device rejected or STALLed HID GET_REPORT control transfer (Win32 ERROR_GEN_FAILURE / 31)".to_string(),
        }
    } else {
        map_win32_error(operation, err)
    }
}

fn map_win32_error(
    operation: &str,
    err: windows::Win32::Foundation::WIN32_ERROR,
) -> SystemCoreError {
    if err == ERROR_ACCESS_DENIED || err == ERROR_SHARING_VIOLATION {
        SystemCoreError::AccessDenied(format!("{operation} failed with Win32 error {}", err.0))
    } else if err == ERROR_DEVICE_NOT_CONNECTED || err == ERROR_GEN_FAILURE {
        SystemCoreError::Disconnected(format!("{operation} failed with Win32 error {}", err.0))
    } else if err == ERROR_OPERATION_ABORTED {
        SystemCoreError::Cancelled(format!("{operation} aborted (Win32 error {})", err.0))
    } else {
        SystemCoreError::PlatformError {
            operation: operation.to_string(),
            detail: format!("Win32 error {}", err.0),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_win32_errors_to_structured_domain_errors() {
        assert!(matches!(
            map_win32_error("CreateFileW", ERROR_ACCESS_DENIED),
            SystemCoreError::AccessDenied(_)
        ));
        assert!(matches!(
            map_win32_error("CreateFileW", ERROR_SHARING_VIOLATION),
            SystemCoreError::AccessDenied(_)
        ));
        assert!(matches!(
            map_win32_error("ReadFile", ERROR_DEVICE_NOT_CONNECTED),
            SystemCoreError::Disconnected(_)
        ));
        assert!(matches!(
            map_win32_error("ReadFile", ERROR_OPERATION_ABORTED),
            SystemCoreError::Cancelled(_)
        ));
        assert!(matches!(
            map_control_transfer_error("HidD_GetInputReport(id=0x03)", ERROR_GEN_FAILURE),
            SystemCoreError::UnsupportedCapability { .. }
        ));
        assert!(matches!(
            map_control_transfer_error("HidD_SetFeature(id=0x06, len=520)", ERROR_GEN_FAILURE),
            SystemCoreError::UnsupportedCapability { .. }
        ));
    }
}
