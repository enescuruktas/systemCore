//! Hardware communication transport implementations.
//!
//! Separates physical/OS I/O channels (Win32 overlapped HID, HIDAPI descriptor reader,
//! and deterministic mock transports) from protocol codecs and device profiles.

pub mod mock;
#[cfg(windows)]
pub mod windows_hid;

pub use mock::{MockHidTransport, MockReadEvent};
#[cfg(windows)]
pub use windows_hid::{WindowsHidTransport, read_hidapi_reconstructed_descriptor};
