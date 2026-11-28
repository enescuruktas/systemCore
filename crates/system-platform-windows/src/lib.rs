//! Isolated native Windows API access layer.
//!
//! All Win32, SetupAPI, CfgMgr32, HID, and Core Audio COM `unsafe` operations are
//! encapsulated behind RAII guards and safe Rust wrappers inside this crate.

#[cfg(windows)]
pub mod audio;
#[cfg(windows)]
pub mod hid;
#[cfg(windows)]
pub mod raii;
#[cfg(windows)]
pub mod setupapi;

#[cfg(windows)]
pub use audio::enumerate_audio_endpoints;
#[cfg(windows)]
pub use hid::{HidNativeMetadata, HidReportIdDescriptor, Win32HidDevice, inspect_hid_device_path};
#[cfg(windows)]
pub use setupapi::{enumerate_bluetooth_devices, enumerate_hid_interfaces, enumerate_usb_devices};
