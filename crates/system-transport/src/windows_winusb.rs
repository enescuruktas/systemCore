use std::sync::atomic::AtomicBool;
use std::time::Duration;
use system_core::{DirectUsbTransport, Result, UsbInterfaceSettings, UsbPipeInfo, UsbSetupPacket};
use system_platform_windows::WinUsbDevice;

/// Direct USB transport backed by Windows native `winusb.dll` (`WinUsbDevice`).
#[derive(Debug)]
pub struct WindowsWinUsbTransport {
    device: WinUsbDevice,
}

impl WindowsWinUsbTransport {
    /// Opens a WinUSB interface path with overlapped I/O and RAII handle management.
    pub fn open(device_path: &str) -> Result<Self> {
        let device = WinUsbDevice::open(device_path)?;
        Ok(Self { device })
    }
}

/// Finds present WinUSB device interface paths matching `vid`, `pid`, optional composite `mi`,
/// and optional Windows interface GUID string without exposing `windows::core::GUID` to callers.
pub fn find_winusb_device_paths(
    vid: u16,
    pid: u16,
    mi: Option<u8>,
    interface_guid: Option<&str>,
) -> Result<Vec<String>> {
    let parsed_guid = match interface_guid {
        Some(g) => Some(system_platform_windows::parse_guid(g)?),
        None => None,
    };
    system_platform_windows::find_winusb_device_paths(vid, pid, mi, parsed_guid.as_ref())
}

impl DirectUsbTransport for WindowsWinUsbTransport {
    fn device_path(&self) -> &str {
        self.device.device_path()
    }

    fn interface_settings(&self) -> Result<UsbInterfaceSettings> {
        self.device.query_interface_settings(0)
    }

    fn query_pipes(&self) -> Result<Vec<UsbPipeInfo>> {
        self.device.query_all_pipes(0)
    }

    fn control_transfer(
        &mut self,
        setup: UsbSetupPacket,
        buffer: &mut [u8],
        timeout: Duration,
    ) -> Result<usize> {
        self.device.control_transfer(setup, buffer, timeout)
    }

    fn read_pipe(
        &mut self,
        pipe_id: u8,
        buffer: &mut [u8],
        timeout: Duration,
        cancel: &AtomicBool,
    ) -> Result<Option<usize>> {
        self.device
            .read_pipe_timeout(pipe_id, buffer, timeout, cancel)
    }

    fn write_pipe(
        &mut self,
        pipe_id: u8,
        data: &[u8],
        timeout: Duration,
        cancel: &AtomicBool,
    ) -> Result<usize> {
        self.device
            .write_pipe_timeout(pipe_id, data, timeout, cancel)
    }
}
