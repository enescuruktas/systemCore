use crate::raii::{DeviceInfoSet, SafeHandle};
use crate::setupapi::get_device_interface_path;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use system_core::{
    Result, SystemCoreError, UsbInterfaceSettings, UsbPipeInfo, UsbSetupPacket, UsbTransferType,
};
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    DIGCF_DEVICEINTERFACE, DIGCF_PRESENT, SP_DEVICE_INTERFACE_DATA, SetupDiEnumDeviceInterfaces,
    SetupDiGetClassDevsW,
};
use windows::Win32::Devices::Usb::{
    GUID_DEVINTERFACE_USB_DEVICE, PIPE_TRANSFER_TIMEOUT, USB_INTERFACE_DESCRIPTOR, USBD_PIPE_TYPE,
    UsbdPipeTypeBulk, UsbdPipeTypeControl, UsbdPipeTypeInterrupt, UsbdPipeTypeIsochronous,
    WINUSB_INTERFACE_HANDLE, WINUSB_PIPE_INFORMATION, WINUSB_SETUP_PACKET, WinUsb_AbortPipe,
    WinUsb_ControlTransfer, WinUsb_Free, WinUsb_GetOverlappedResult, WinUsb_Initialize,
    WinUsb_QueryInterfaceSettings, WinUsb_QueryPipe, WinUsb_ReadPipe, WinUsb_SetPipePolicy,
    WinUsb_WritePipe,
};
use windows::Win32::Foundation::{
    ERROR_ACCESS_DENIED, ERROR_BAD_COMMAND, ERROR_DEVICE_NOT_CONNECTED, ERROR_GEN_FAILURE,
    ERROR_IO_INCOMPLETE, ERROR_IO_PENDING, ERROR_NO_MORE_ITEMS, ERROR_OPERATION_ABORTED,
    ERROR_SEM_TIMEOUT, ERROR_SHARING_VIOLATION, GENERIC_READ, GENERIC_WRITE, GetLastError,
    WAIT_OBJECT_0, WAIT_TIMEOUT, WIN32_ERROR,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_FLAG_OVERLAPPED, FILE_SHARE_READ, FILE_SHARE_WRITE,
    OPEN_EXISTING,
};
use windows::Win32::System::IO::{CancelIoEx, OVERLAPPED};
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
use windows::core::{GUID, PCWSTR};

/// RAII wrapper around `WINUSB_INTERFACE_HANDLE` that calls `WinUsb_Free` on drop.
#[derive(Debug)]
pub struct WinUsbHandle(WINUSB_INTERFACE_HANDLE);

// SAFETY: A WinUSB interface handle is an opaque OS handle safe to move between threads
// when access is externally synchronized (mutably borrowed on `&mut self` in transports).
unsafe impl Send for WinUsbHandle {}

impl WinUsbHandle {
    pub fn new(handle: WINUSB_INTERFACE_HANDLE) -> Result<Self> {
        if handle.is_invalid() || handle.0.is_null() {
            return Err(SystemCoreError::PlatformError {
                operation: "WinUsb_Initialize".to_string(),
                detail: "Received invalid or null WINUSB_INTERFACE_HANDLE".to_string(),
            });
        }
        Ok(Self(handle))
    }

    pub fn raw(&self) -> WINUSB_INTERFACE_HANDLE {
        self.0
    }
}

impl Drop for WinUsbHandle {
    fn drop(&mut self) {
        if !self.0.is_invalid() && !self.0.0.is_null() {
            // SAFETY: `self.0` was initialized by `WinUsb_Initialize` and is freed exactly once
            // before the underlying `SafeHandle` is closed.
            let _ = unsafe { WinUsb_Free(self.0) };
        }
    }
}

/// Safe native WinUSB device interface wrapper with RAII resource management,
/// explicit timeouts, and cancellable overlapped pipe I/O.
#[derive(Debug)]
pub struct WinUsbDevice {
    device_path: String,
    // IMPORTANT: `winusb` MUST be declared before `file` so Rust drops `WinUsbHandle`
    // (`WinUsb_Free`) strictly before closing the underlying Win32 file handle (`CloseHandle`).
    winusb: WinUsbHandle,
    file: SafeHandle,
}

impl WinUsbDevice {
    /// Opens a WinUSB device interface path with `FILE_FLAG_OVERLAPPED` and calls `WinUsb_Initialize`.
    pub fn open(device_path: &str) -> Result<Self> {
        let wide: Vec<u16> = OsStr::new(device_path)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();

        // SAFETY: `wide` is a valid NUL-terminated UTF-16 path. No raw pointers outlive this call.
        let handle = unsafe {
            CreateFileW(
                PCWSTR(wide.as_ptr()),
                GENERIC_READ.0 | GENERIC_WRITE.0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL | FILE_FLAG_OVERLAPPED,
                None,
            )
        }
        .map_err(|_| {
            // SAFETY: Reads thread-local Win32 last error immediately after failure.
            let code = unsafe { GetLastError() };
            map_winusb_error("CreateFileW(WinUSB)", device_path, code)
        })?;

        let file = SafeHandle::new(handle)?;
        let mut raw_winusb = WINUSB_INTERFACE_HANDLE::default();

        // SAFETY: `file.raw()` is a valid overlapped Win32 device handle and `raw_winusb` is a valid out-pointer.
        unsafe { WinUsb_Initialize(file.raw(), &mut raw_winusb) }.map_err(|_| {
            // SAFETY: Reads thread-local Win32 last error immediately after failure.
            let code = unsafe { GetLastError() };
            map_winusb_error("WinUsb_Initialize", device_path, code)
        })?;

        let winusb = WinUsbHandle::new(raw_winusb)?;
        Ok(Self {
            device_path: device_path.to_string(),
            winusb,
            file,
        })
    }

    pub fn device_path(&self) -> &str {
        &self.device_path
    }

    /// Calls `WinUsb_QueryInterfaceSettings` for the given alternate setting index (usually `0`).
    pub fn query_interface_settings(
        &self,
        alternate_interface_number: u8,
    ) -> Result<UsbInterfaceSettings> {
        let mut desc = USB_INTERFACE_DESCRIPTOR::default();
        // SAFETY: `self.winusb.raw()` is a valid initialized WinUSB handle and `desc` is a valid out-pointer.
        unsafe {
            WinUsb_QueryInterfaceSettings(self.winusb.raw(), alternate_interface_number, &mut desc)
        }
        .map_err(|_| {
            let code = unsafe { GetLastError() };
            map_winusb_error("WinUsb_QueryInterfaceSettings", &self.device_path, code)
        })?;

        Ok(UsbInterfaceSettings {
            interface_number: desc.bInterfaceNumber,
            alternate_setting: desc.bAlternateSetting,
            num_endpoints: desc.bNumEndpoints,
            interface_class: desc.bInterfaceClass,
            interface_subclass: desc.bInterfaceSubClass,
            interface_protocol: desc.bInterfaceProtocol,
        })
    }

    /// Calls `WinUsb_QueryPipe` for a single pipe index on the given alternate setting.
    pub fn query_pipe(
        &self,
        alternate_interface_number: u8,
        pipe_index: u8,
    ) -> Result<UsbPipeInfo> {
        let mut info = WINUSB_PIPE_INFORMATION::default();
        // SAFETY: `self.winusb.raw()` is valid and `info` is a properly aligned out-pointer.
        unsafe {
            WinUsb_QueryPipe(
                self.winusb.raw(),
                alternate_interface_number,
                pipe_index,
                &mut info,
            )
        }
        .map_err(|_| {
            let code = unsafe { GetLastError() };
            map_winusb_error("WinUsb_QueryPipe", &self.device_path, code)
        })?;

        Ok(UsbPipeInfo {
            pipe_id: info.PipeId,
            pipe_type: map_usbd_pipe_type(info.PipeType),
            max_packet_size: info.MaximumPacketSize,
            interval: info.Interval,
        })
    }

    /// Enumerates all pipes exposed on `alternate_interface_number`.
    pub fn query_all_pipes(&self, alternate_interface_number: u8) -> Result<Vec<UsbPipeInfo>> {
        let settings = self.query_interface_settings(alternate_interface_number)?;
        let mut pipes = Vec::with_capacity(usize::from(settings.num_endpoints));
        for idx in 0..settings.num_endpoints {
            pipes.push(self.query_pipe(alternate_interface_number, idx)?);
        }
        Ok(pipes)
    }

    /// Configures `PIPE_TRANSFER_TIMEOUT` (in milliseconds) for `pipe_id` via `WinUsb_SetPipePolicy`.
    pub fn set_pipe_timeout(&self, pipe_id: u8, timeout: Duration) -> Result<()> {
        let timeout_ms: u32 = timeout.as_millis().clamp(1, u32::MAX as u128) as u32;
        // SAFETY: `self.winusb.raw()` is valid; `&timeout_ms` points to 4 readable bytes matching `size_of::<u32>()`.
        unsafe {
            WinUsb_SetPipePolicy(
                self.winusb.raw(),
                pipe_id,
                PIPE_TRANSFER_TIMEOUT,
                std::mem::size_of::<u32>() as u32,
                (&timeout_ms as *const u32).cast(),
            )
        }
        .map_err(|_| {
            let code = unsafe { GetLastError() };
            map_winusb_error("WinUsb_SetPipePolicy", &self.device_path, code)
        })
    }

    /// Executes an exact-length EP0 USB control transfer via overlapped `WinUsb_ControlTransfer`
    /// with caller-bounded timeout and clean `CancelIoEx` drain on expiration.
    ///
    /// Returns the exact number of bytes transferred by the USB stack without HID TLC padding.
    pub fn control_transfer(
        &self,
        setup: UsbSetupPacket,
        buffer: &mut [u8],
        timeout: Duration,
    ) -> Result<usize> {
        let req_len = usize::from(setup.length);
        if req_len > buffer.len() {
            return Err(SystemCoreError::InvalidArgument(format!(
                "Control transfer length ({req_len}) exceeds provided buffer ({})",
                buffer.len()
            )));
        }

        let event = create_manual_reset_event()?;
        let mut overlapped = OVERLAPPED {
            hEvent: event.raw(),
            ..Default::default()
        };

        let win_setup = WINUSB_SETUP_PACKET {
            RequestType: setup.request_type,
            Request: setup.request,
            Value: setup.value,
            Index: setup.index,
            Length: setup.length,
        };

        let buf_slice = if req_len == 0 {
            None
        } else {
            Some(&mut buffer[..req_len])
        };

        // SAFETY: `self.winusb.raw()` is valid; `buf_slice` (when `Some`) has exact length
        // `setup.length` and remains alive until completion or `CancelIoEx` + synchronous drain.
        // Passing `None` for `LengthTransferred` follows WinUSB overlapped contract.
        let immediate = unsafe {
            WinUsb_ControlTransfer(
                self.winusb.raw(),
                win_setup,
                buf_slice,
                None,
                Some(&overlapped),
            )
        };

        match immediate {
            Ok(()) => {
                let mut transferred: u32 = 0;
                // SAFETY: Overlapped control transfer completed synchronously; retrieve byte count.
                unsafe {
                    WinUsb_GetOverlappedResult(
                        self.winusb.raw(),
                        &overlapped,
                        &mut transferred,
                        false,
                    )
                }
                .map_err(|_| {
                    let code = unsafe { GetLastError() };
                    map_winusb_error("WinUsb_ControlTransfer", &self.device_path, code)
                })?;
                Ok(transferred as usize)
            }
            Err(_) => {
                // SAFETY: Reads thread-local Win32 last error immediately after failure.
                let code = unsafe { GetLastError() };
                if code != ERROR_IO_PENDING {
                    return Err(map_winusb_error(
                        "WinUsb_ControlTransfer",
                        &self.device_path,
                        code,
                    ));
                }
                let no_cancel = AtomicBool::new(false);
                match self.wait_overlapped_or_cancel(
                    "WinUsb_ControlTransfer",
                    None,
                    &event,
                    &mut overlapped,
                    timeout,
                    &no_cancel,
                    false,
                )? {
                    Some(n) => Ok(n),
                    None => Err(SystemCoreError::Timeout {
                        context: "WinUsb_ControlTransfer".to_string(),
                        timeout_ms: timeout.as_millis() as u64,
                    }),
                }
            }
        }
    }

    /// Reads from an IN pipe (`pipe_id | 0x80`) using overlapped I/O with explicit timeout
    /// and cooperative cancellation. Returns `Ok(None)` on clean timeout.
    pub fn read_pipe_timeout(
        &self,
        pipe_id: u8,
        buffer: &mut [u8],
        timeout: Duration,
        cancel: &AtomicBool,
    ) -> Result<Option<usize>> {
        if cancel.load(Ordering::Relaxed) {
            return Err(SystemCoreError::Cancelled("WinUsb_ReadPipe".to_string()));
        }
        if buffer.is_empty() {
            return Err(SystemCoreError::InvalidArgument(
                "WinUSB read_pipe buffer cannot be empty".to_string(),
            ));
        }

        let event = create_manual_reset_event()?;
        let mut overlapped = OVERLAPPED {
            hEvent: event.raw(),
            ..Default::default()
        };

        // SAFETY: `self.winusb.raw()` is valid; `buffer` and `overlapped` remain pinned on the stack
        // until `wait_overlapped_or_cancel` guarantees the kernel has completed or aborted the IRP.
        // Passing `None` for `LengthTransferred` follows WinUSB overlapped contract.
        let immediate = unsafe {
            WinUsb_ReadPipe(
                self.winusb.raw(),
                pipe_id,
                Some(buffer),
                None,
                Some(&overlapped),
            )
        };

        match immediate {
            Ok(()) => {
                let mut transferred: u32 = 0;
                // SAFETY: Overlapped pipe read completed synchronously; retrieve byte count.
                unsafe {
                    WinUsb_GetOverlappedResult(
                        self.winusb.raw(),
                        &overlapped,
                        &mut transferred,
                        false,
                    )
                }
                .map_err(|_| {
                    let code = unsafe { GetLastError() };
                    map_winusb_error("WinUsb_ReadPipe", &self.device_path, code)
                })?;
                Ok(Some(transferred as usize))
            }
            Err(_) => {
                // SAFETY: Reads thread-local Win32 last error immediately after failure.
                let code = unsafe { GetLastError() };
                if code != ERROR_IO_PENDING {
                    return Err(map_winusb_error("WinUsb_ReadPipe", &self.device_path, code));
                }
                self.wait_overlapped_or_cancel(
                    "WinUsb_ReadPipe",
                    Some(pipe_id),
                    &event,
                    &mut overlapped,
                    timeout,
                    cancel,
                    true,
                )
            }
        }
    }

    /// Writes to an OUT pipe using overlapped I/O with explicit timeout and cancellation.
    pub fn write_pipe_timeout(
        &self,
        pipe_id: u8,
        data: &[u8],
        timeout: Duration,
        cancel: &AtomicBool,
    ) -> Result<usize> {
        if cancel.load(Ordering::Relaxed) {
            return Err(SystemCoreError::Cancelled("WinUsb_WritePipe".to_string()));
        }
        if data.is_empty() {
            return Err(SystemCoreError::InvalidArgument(
                "WinUSB write_pipe payload cannot be empty".to_string(),
            ));
        }

        let event = create_manual_reset_event()?;
        let mut overlapped = OVERLAPPED {
            hEvent: event.raw(),
            ..Default::default()
        };

        // SAFETY: `self.winusb.raw()` is valid; `data` and `overlapped` remain valid until completion/abort.
        // Passing `None` for `LengthTransferred` follows WinUSB overlapped contract.
        let immediate =
            unsafe { WinUsb_WritePipe(self.winusb.raw(), pipe_id, data, None, Some(&overlapped)) };

        match immediate {
            Ok(()) => {
                let mut transferred: u32 = 0;
                // SAFETY: Overlapped pipe write completed synchronously; retrieve byte count.
                unsafe {
                    WinUsb_GetOverlappedResult(
                        self.winusb.raw(),
                        &overlapped,
                        &mut transferred,
                        false,
                    )
                }
                .map_err(|_| {
                    let code = unsafe { GetLastError() };
                    map_winusb_error("WinUsb_WritePipe", &self.device_path, code)
                })?;
                Ok(transferred as usize)
            }
            Err(_) => {
                // SAFETY: Reads thread-local Win32 last error immediately after failure.
                let code = unsafe { GetLastError() };
                if code != ERROR_IO_PENDING {
                    return Err(map_winusb_error(
                        "WinUsb_WritePipe",
                        &self.device_path,
                        code,
                    ));
                }
                match self.wait_overlapped_or_cancel(
                    "WinUsb_WritePipe",
                    Some(pipe_id),
                    &event,
                    &mut overlapped,
                    timeout,
                    cancel,
                    false,
                )? {
                    Some(n) => Ok(n),
                    None => Err(SystemCoreError::Timeout {
                        context: format!("WinUsb_WritePipe(0x{pipe_id:02X})"),
                        timeout_ms: timeout.as_millis() as u64,
                    }),
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn wait_overlapped_or_cancel(
        &self,
        operation: &str,
        pipe_id: Option<u8>,
        event: &SafeHandle,
        overlapped: &mut OVERLAPPED,
        timeout: Duration,
        cancel: &AtomicBool,
        timeout_as_none: bool,
    ) -> Result<Option<usize>> {
        let deadline = Instant::now() + timeout;
        loop {
            if cancel.load(Ordering::Relaxed) {
                self.abort_and_drain(pipe_id, overlapped);
                return Err(SystemCoreError::Cancelled(operation.to_string()));
            }

            let now = Instant::now();
            if now >= deadline {
                self.abort_and_drain(pipe_id, overlapped);
                if timeout_as_none {
                    return Ok(None);
                }
                return Err(SystemCoreError::Timeout {
                    context: operation.to_string(),
                    timeout_ms: timeout.as_millis() as u64,
                });
            }

            let slice_ms = (deadline - now).min(Duration::from_millis(25)).as_millis() as u32;
            // SAFETY: `event.raw()` is a valid Win32 event handle owned by `event`.
            let wait = unsafe { WaitForSingleObject(event.raw(), slice_ms.max(1)) };
            if wait == WAIT_OBJECT_0 {
                let mut transferred: u32 = 0;
                // SAFETY: Overlapped operation has signaled completion; `overlapped` is valid.
                let res = unsafe {
                    WinUsb_GetOverlappedResult(
                        self.winusb.raw(),
                        overlapped,
                        &mut transferred,
                        false,
                    )
                };
                return match res {
                    Ok(()) => Ok(Some(transferred as usize)),
                    Err(_) => {
                        let code = unsafe { GetLastError() };
                        if code == ERROR_IO_INCOMPLETE {
                            continue;
                        }
                        Err(map_winusb_error(operation, &self.device_path, code))
                    }
                };
            } else if wait != WAIT_TIMEOUT {
                self.abort_and_drain(pipe_id, overlapped);
                let code = unsafe { GetLastError() };
                return Err(map_winusb_error(operation, &self.device_path, code));
            }
        }
    }

    fn abort_and_drain(&self, pipe_id: Option<u8>, overlapped: &mut OVERLAPPED) {
        // SAFETY: Cancels pending overlapped I/O on the underlying file handle (and aborts the
        // non-EP0 pipe when applicable), then waits synchronously via `WinUsb_GetOverlappedResult(..., true)`
        // so the stack `OVERLAPPED` and caller buffer are never referenced by the kernel after return.
        unsafe {
            let _ = CancelIoEx(self.file.raw(), Some(overlapped));
            if let Some(pid) = pipe_id {
                let _ = WinUsb_AbortPipe(self.winusb.raw(), pid);
            }
            let mut drained: u32 = 0;
            let _ = WinUsb_GetOverlappedResult(self.winusb.raw(), overlapped, &mut drained, true);
        }
    }
}

/// Parses a standard Windows GUID string (`{xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx}` or without braces).
pub fn parse_guid(input: &str) -> Result<GUID> {
    let trimmed = input.trim().trim_start_matches('{').trim_end_matches('}');
    if !trimmed.is_ascii() {
        return Err(SystemCoreError::InvalidArgument(format!(
            "Invalid Windows GUID format (non-ASCII characters): '{input}'"
        )));
    }
    let parts: Vec<&str> = trimmed.split('-').collect();
    if parts.len() != 5
        || parts[0].len() != 8
        || parts[1].len() != 4
        || parts[2].len() != 4
        || parts[3].len() != 4
        || parts[4].len() != 12
    {
        return Err(SystemCoreError::InvalidArgument(format!(
            "Invalid Windows GUID format: '{input}'"
        )));
    }
    let data1 = u32::from_str_radix(parts[0], 16)
        .map_err(|e| SystemCoreError::InvalidArgument(format!("Invalid GUID data1: {e}")))?;
    let data2 = u16::from_str_radix(parts[1], 16)
        .map_err(|e| SystemCoreError::InvalidArgument(format!("Invalid GUID data2: {e}")))?;
    let data3 = u16::from_str_radix(parts[2], 16)
        .map_err(|e| SystemCoreError::InvalidArgument(format!("Invalid GUID data3: {e}")))?;

    let mut data4 = [0u8; 8];
    let tail = format!("{}{}", parts[3], parts[4]);
    for (idx, slot) in data4.iter_mut().enumerate() {
        let byte_hex = &tail[idx * 2..idx * 2 + 2];
        *slot = u8::from_str_radix(byte_hex, 16)
            .map_err(|e| SystemCoreError::InvalidArgument(format!("Invalid GUID data4: {e}")))?;
    }

    Ok(GUID::from_values(data1, data2, data3, data4))
}

/// Enumerates present device interface paths registered under `interface_guid`.
pub fn enumerate_winusb_interface_paths(interface_guid: &GUID) -> Result<Vec<String>> {
    // SAFETY: Valid interface GUID pointer; returned `HDEVINFO` is immediately wrapped in RAII `DeviceInfoSet`.
    let raw_set = unsafe {
        SetupDiGetClassDevsW(
            Some(interface_guid),
            None,
            None,
            DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
        )
    }
    .map_err(|e| SystemCoreError::PlatformError {
        operation: "SetupDiGetClassDevsW(WinUSB)".to_string(),
        detail: e.to_string(),
    })?;

    let dev_info = DeviceInfoSet::new(raw_set)?;
    let mut paths = Vec::new();
    let mut index: u32 = 0;

    loop {
        let mut if_data = SP_DEVICE_INTERFACE_DATA {
            cbSize: std::mem::size_of::<SP_DEVICE_INTERFACE_DATA>() as u32,
            ..Default::default()
        };

        // SAFETY: `dev_info.raw()` is valid; `if_data.cbSize` is initialized as required by SetupAPI.
        let ok = unsafe {
            SetupDiEnumDeviceInterfaces(dev_info.raw(), None, interface_guid, index, &mut if_data)
        };

        if ok.is_err() {
            let err = unsafe { GetLastError() };
            if err == ERROR_NO_MORE_ITEMS {
                break;
            }
            return Err(SystemCoreError::PlatformError {
                operation: "SetupDiEnumDeviceInterfaces(WinUSB)".to_string(),
                detail: format!("Win32 error {}", err.0),
            });
        }

        if let Some(path) = get_device_interface_path(&dev_info, &if_data, None) {
            paths.push(path);
        }

        index += 1;
    }

    Ok(paths)
}

/// Finds present WinUSB device paths matching `vid`, `pid`, and optional `mi` under either
/// a custom `interface_guid` or `GUID_DEVINTERFACE_USB_DEVICE`.
pub fn find_winusb_device_paths(
    vid: u16,
    pid: u16,
    mi: Option<u8>,
    interface_guid: Option<&GUID>,
) -> Result<Vec<String>> {
    let guid = interface_guid
        .copied()
        .unwrap_or(GUID_DEVINTERFACE_USB_DEVICE);
    let all = enumerate_winusb_interface_paths(&guid)?;
    let vid_token = format!("vid_{vid:04x}");
    let pid_token = format!("pid_{pid:04x}");
    let mi_token = mi.map(|m| format!("mi_{m:02x}"));

    Ok(all
        .into_iter()
        .filter(|path| {
            let lower = path.to_ascii_lowercase();
            lower.contains(&vid_token)
                && lower.contains(&pid_token)
                && mi_token
                    .as_ref()
                    .is_none_or(|token| lower.contains(token.as_str()))
        })
        .collect())
}

fn create_manual_reset_event() -> Result<SafeHandle> {
    // SAFETY: Standard anonymous manual-reset unsignaled event.
    let raw = unsafe { CreateEventW(None, true, false, None) }.map_err(|e| {
        SystemCoreError::PlatformError {
            operation: "CreateEventW".to_string(),
            detail: e.to_string(),
        }
    })?;
    SafeHandle::new(raw)
}

pub(crate) fn map_usbd_pipe_type(pipe_type: USBD_PIPE_TYPE) -> UsbTransferType {
    if pipe_type == UsbdPipeTypeControl {
        UsbTransferType::Control
    } else if pipe_type == UsbdPipeTypeIsochronous {
        UsbTransferType::Isochronous
    } else if pipe_type == UsbdPipeTypeBulk {
        UsbTransferType::Bulk
    } else if pipe_type == UsbdPipeTypeInterrupt {
        UsbTransferType::Interrupt
    } else {
        UsbTransferType::Control
    }
}

pub(crate) fn map_winusb_error(operation: &str, path: &str, code: WIN32_ERROR) -> SystemCoreError {
    match code {
        ERROR_ACCESS_DENIED | ERROR_SHARING_VIOLATION => {
            SystemCoreError::AccessDenied(format!("{operation} ({path}): Win32 error {}", code.0))
        }
        ERROR_DEVICE_NOT_CONNECTED | ERROR_BAD_COMMAND => {
            SystemCoreError::Disconnected(path.to_string())
        }
        ERROR_SEM_TIMEOUT => SystemCoreError::Timeout {
            context: operation.to_string(),
            timeout_ms: 0,
        },
        ERROR_OPERATION_ABORTED => SystemCoreError::Cancelled(operation.to_string()),
        ERROR_GEN_FAILURE => SystemCoreError::UnsupportedCapability {
            capability: operation.to_string(),
            reason: "USB device STALLed or rejected the transfer (Win32 ERROR_GEN_FAILURE / 31)"
                .to_string(),
        },
        other => SystemCoreError::PlatformError {
            operation: operation.to_string(),
            detail: format!("Win32 error {} on {path}", other.0),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_invalid_winusb_handle() {
        assert!(WinUsbHandle::new(WINUSB_INTERFACE_HANDLE::default()).is_err());
    }

    #[test]
    fn parses_valid_and_rejects_malformed_guids() {
        let g = parse_guid("{A5DCBF10-6530-11D2-901F-00C04FB951ED}").expect("valid guid");
        assert_eq!(g, GUID_DEVINTERFACE_USB_DEVICE);
        assert!(parse_guid("not-a-guid").is_err());
        assert!(parse_guid("{GGGGGGGG-6530-11D2-901F-00C04FB951ED}").is_err());
        // Multi-byte UTF-8 matching byte lengths 8-4-4-4-12 must error cleanly, never panic.
        assert!(parse_guid("{A5DCBF10-6530-11D2-éé-00C04FB951ED}").is_err());
    }

    #[test]
    fn maps_winusb_errors_and_pipe_types_cleanly() {
        assert!(matches!(
            map_winusb_error("WinUsb_ControlTransfer", "p", ERROR_GEN_FAILURE),
            SystemCoreError::UnsupportedCapability { .. }
        ));
        assert!(matches!(
            map_winusb_error("WinUsb_ReadPipe", "p", ERROR_DEVICE_NOT_CONNECTED),
            SystemCoreError::Disconnected(_)
        ));
        assert!(matches!(
            map_winusb_error("WinUsb_ReadPipe", "p", ERROR_ACCESS_DENIED),
            SystemCoreError::AccessDenied(_)
        ));
        assert!(matches!(
            map_winusb_error("WinUsb_ReadPipe", "p", ERROR_SEM_TIMEOUT),
            SystemCoreError::Timeout { .. }
        ));
        assert_eq!(
            map_usbd_pipe_type(UsbdPipeTypeInterrupt),
            UsbTransferType::Interrupt
        );
        assert_eq!(map_usbd_pipe_type(UsbdPipeTypeBulk), UsbTransferType::Bulk);
    }
}
