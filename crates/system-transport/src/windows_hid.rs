use std::ffi::CString;
use std::sync::atomic::AtomicBool;
use std::time::Duration;
use system_core::traits::RawDescriptor;
use system_core::{
    DescriptorSource, HidInterfaceInfo, HidReportKind, HidTransport, Result, SystemCoreError,
};
use system_platform_windows::{Win32HidDevice, inspect_hid_device_path};
use tracing::debug;

/// Maximum HID report descriptor size per USB HID / HIDAPI specification (`HID_API_MAX_REPORT_DESCRIPTOR_SIZE`).
const HIDAPI_MAX_DESCRIPTOR_SIZE: usize = 4096;

/// Native Windows HID transport combining overlapped Win32 HID I/O with
/// HIDAPI reconstructed report descriptor retrieval.
pub struct WindowsHidTransport {
    device: Win32HidDevice,
    streaming_enabled: bool,
}

impl WindowsHidTransport {
    /// Opens a HID interface for overlapped streaming reads + control report queries.
    ///
    /// If streaming access (`GENERIC_READ`) is denied by Windows (e.g., exclusive HID collection),
    /// falls back to query-only mode so `GetInputReport` / `GetFeatureReport` / descriptor
    /// inspection can still be attempted, while reporting `AccessDenied` on passive reads.
    pub fn open(device_path: &str, interface_number: Option<i32>) -> Result<Self> {
        match Win32HidDevice::open(device_path, interface_number) {
            Ok(device) => Ok(Self {
                device,
                streaming_enabled: true,
            }),
            Err(SystemCoreError::AccessDenied(reason)) => {
                debug!(
                    path = device_path,
                    reason = %reason,
                    "Streaming HID open denied; falling back to query-only handle"
                );
                let device = Win32HidDevice::open_query_only(device_path, interface_number)?;
                Ok(Self {
                    device,
                    streaming_enabled: false,
                })
            }
            Err(err) => Err(err),
        }
    }

    /// Opens a HID interface strictly in read-only mode (falls back to query-only on
    /// `AccessDenied`; never requests `GENERIC_WRITE`).
    pub fn open_read_only(device_path: &str, interface_number: Option<i32>) -> Result<Self> {
        match Win32HidDevice::open_read_only(device_path, interface_number) {
            Ok(device) => Ok(Self {
                device,
                streaming_enabled: true,
            }),
            Err(SystemCoreError::AccessDenied(reason)) => {
                debug!(
                    path = device_path,
                    reason = %reason,
                    "Read-only streaming HID open denied; falling back to query-only handle"
                );
                let device = Win32HidDevice::open_query_only(device_path, interface_number)?;
                Ok(Self {
                    device,
                    streaming_enabled: false,
                })
            }
            Err(err) => Err(err),
        }
    }

    pub fn streaming_enabled(&self) -> bool {
        self.streaming_enabled
    }

    pub fn can_write(&self) -> bool {
        self.device.can_write()
    }

    pub fn report_id_groups(&self) -> Vec<(HidReportKind, Vec<u8>)> {
        self.device
            .metadata()
            .report_ids
            .iter()
            .map(|g| (g.kind, g.report_ids.clone()))
            .collect()
    }
}

/// Transport-level HID interface metadata decoupled from Windows-specific structs.
#[derive(Debug, Clone)]
pub struct HidInterfaceMetadata {
    pub interface_info: HidInterfaceInfo,
    pub report_id_groups: Vec<(HidReportKind, Vec<u8>)>,
}

/// Inspects native Windows HID caps and report ID groups for a device path without
/// leaking platform-specific metadata types into higher diagnostic layers.
pub fn inspect_hid_interface_metadata(
    device_path: &str,
    interface_number: Option<i32>,
) -> Result<HidInterfaceMetadata> {
    let meta = inspect_hid_device_path(device_path, interface_number)?;
    let report_id_groups = meta
        .report_ids
        .into_iter()
        .map(|g| (g.kind, g.report_ids))
        .collect();
    Ok(HidInterfaceMetadata {
        interface_info: meta.interface_info,
        report_id_groups,
    })
}

impl HidTransport for WindowsHidTransport {
    fn device_path(&self) -> &str {
        self.device.device_path()
    }

    fn interface_info(&self) -> &HidInterfaceInfo {
        &self.device.metadata().interface_info
    }

    fn read_input_timeout(
        &mut self,
        timeout: Duration,
        cancel: &AtomicBool,
    ) -> Result<Option<Vec<u8>>> {
        if !self.streaming_enabled {
            return Err(SystemCoreError::AccessDenied(
                "HID interface opened in query-only mode; Windows denied streaming read access"
                    .to_string(),
            ));
        }
        self.device.read_input_overlapped(timeout, cancel)
    }

    fn get_input_report(&mut self, report_id: u8, report_length: usize) -> Result<Vec<u8>> {
        self.device.get_input_report(report_id, report_length)
    }

    fn get_feature_report(&mut self, report_id: u8, report_length: usize) -> Result<Vec<u8>> {
        self.device.get_feature_report(report_id, report_length)
    }

    fn set_feature_report(&mut self, data: &[u8]) -> Result<()> {
        self.device.set_feature_report(data)
    }

    fn write_output_report(&mut self, data: &[u8]) -> Result<usize> {
        self.device.write_output_report(data)
    }

    fn read_descriptor(&mut self) -> Result<RawDescriptor> {
        read_hidapi_reconstructed_descriptor(self.device.device_path())
    }
}

/// Retrieves a Windows HIDAPI reconstructed report descriptor for a given Windows device path.
///
/// Explicitly marks the returned descriptor with `DescriptorSource::WindowsHidApiReconstructed`
/// because Windows HIDAPI synthesizes descriptor bytes from `HidP_GetCaps` / value & button caps
/// rather than performing a raw USB `GET_DESCRIPTOR` bus transfer.
pub fn read_hidapi_reconstructed_descriptor(device_path: &str) -> Result<RawDescriptor> {
    let api = hidapi::HidApi::new().map_err(|e| SystemCoreError::PlatformError {
        operation: "HidApi::new".to_string(),
        detail: e.to_string(),
    })?;

    let c_path = CString::new(device_path).map_err(|_| {
        SystemCoreError::InvalidArgument(
            "HID device path contains an interior NUL byte".to_string(),
        )
    })?;

    let dev = api.open_path(&c_path).map_err(|e| {
        let msg = e.to_string();
        if msg.to_ascii_lowercase().contains("access") || msg.contains("denied") {
            SystemCoreError::AccessDenied(format!("hidapi open_path failed: {msg}"))
        } else {
            SystemCoreError::PlatformError {
                operation: "HidApi::open_path".to_string(),
                detail: msg,
            }
        }
    })?;

    let mut buf = vec![0u8; HIDAPI_MAX_DESCRIPTOR_SIZE];
    let len = dev
        .get_report_descriptor(&mut buf)
        .map_err(|e| SystemCoreError::PlatformError {
            operation: "HidDevice::get_report_descriptor".to_string(),
            detail: e.to_string(),
        })?;
    buf.truncate(len);

    if buf.is_empty() {
        return Err(SystemCoreError::UnsupportedCapability {
            capability: "hid_descriptor_read".to_string(),
            reason: "Windows HIDAPI returned an empty (0-byte) report descriptor".to_string(),
        });
    }

    Ok(RawDescriptor {
        bytes: buf,
        source: DescriptorSource::WindowsHidApiReconstructed,
        note: "Reconstructed by Windows HIDAPI from Windows preparsed HID caps; NOT a raw USB bus descriptor capture."
            .to_string(),
    })
}
