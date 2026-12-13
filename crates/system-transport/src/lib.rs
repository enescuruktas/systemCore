//! Hardware communication transport implementations.
//!
//! Separates physical/OS I/O channels (Win32 overlapped HID, HIDAPI descriptor reader,
//! and deterministic mock transports) from protocol codecs and device profiles.

pub mod audio;
pub mod gatt;
pub mod lighting;
pub mod mock;
#[cfg(windows)]
pub mod windows_hid;
#[cfg(windows)]
pub mod windows_winusb;

#[cfg(windows)]
pub use audio::WindowsAudioTransport;
pub use audio::{AudioControlTransport, AudioEndpointSnapshot, MockAudioTransport};
#[cfg(windows)]
pub use gatt::WindowsGattTransport;
pub use gatt::{GattReadOnlyTransport, MockGattTransport};
#[cfg(windows)]
pub use lighting::WindowsLampArrayTransport;
pub use lighting::{LampArraySnapshot, LampArrayTransport, MockLampArrayTransport};
pub use mock::{MockDirectUsbTransport, MockHidTransport, MockReadEvent};
#[cfg(windows)]
pub use windows_hid::{
    HidInterfaceMetadata, WindowsHidTransport, inspect_hid_interface_metadata,
    read_hidapi_reconstructed_descriptor,
};
#[cfg(windows)]
pub use windows_winusb::{WindowsWinUsbTransport, find_winusb_device_paths};
