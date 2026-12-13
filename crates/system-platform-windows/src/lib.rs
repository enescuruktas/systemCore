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
pub mod telemetry;
#[cfg(windows)]
pub mod usb;
#[cfg(windows)]
pub mod winusb;

#[cfg(windows)]
pub use audio::{AudioLevels, WasapiLoopbackCapture, analyze_mono_pcm, enumerate_audio_endpoints};
#[cfg(windows)]
pub use hid::{HidNativeMetadata, HidReportIdDescriptor, Win32HidDevice, inspect_hid_device_path};
#[cfg(windows)]
pub use setupapi::{enumerate_bluetooth_devices, enumerate_hid_interfaces, enumerate_usb_devices};
#[cfg(windows)]
pub use telemetry::{CpuLoadSample, CpuLoadSampler, compute_cpu_sample};
#[cfg(windows)]
pub use usb::{
    RawUsbPortDevice, RawUsbTopology, enumerate_usb_topology_raw, try_get_raw_hid_report_descriptor,
};
#[cfg(windows)]
pub use winusb::{
    WinUsbDevice, WinUsbHandle, enumerate_winusb_interface_paths, find_winusb_device_paths,
    parse_guid,
};
