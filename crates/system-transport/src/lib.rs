//! Hardware communication transport implementations.
//!
//! Separates physical/OS I/O channels (Win32 overlapped HID, HIDAPI descriptor reader,
//! and deterministic mock transports) from protocol codecs and device profiles.

pub mod mock;
#[cfg(windows)]
pub mod windows_hid;
#[cfg(windows)]
pub mod windows_winusb;

pub use mock::{MockDirectUsbTransport, MockHidTransport, MockReadEvent};
#[cfg(windows)]
pub use windows_hid::{
    HidInterfaceMetadata, WindowsHidTransport, inspect_hid_interface_metadata,
    read_hidapi_reconstructed_descriptor,
};
#[cfg(windows)]
pub use windows_winusb::{WindowsWinUsbTransport, find_winusb_device_paths};
