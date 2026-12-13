//! Isolated native Windows API access layer.
//!
//! All Win32, SetupAPI, CfgMgr32, HID, and Core Audio COM `unsafe` operations are
//! encapsulated behind RAII guards and safe Rust wrappers inside this crate.

#[cfg(windows)]
pub mod audio;
#[cfg(windows)]
pub mod bluetooth;
#[cfg(windows)]
pub mod hid;
#[cfg(windows)]
pub mod keyboard_output;
#[cfg(windows)]
pub mod lighting;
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
pub use audio::{
    AudioEndpointVolumeState, AudioLevels, WasapiLoopbackCapture, analyze_mono_pcm,
    enumerate_audio_endpoints, read_audio_endpoint_volume, sample_default_render_loopback_peak,
    set_audio_endpoint_mute, set_audio_endpoint_volume,
};
#[cfg(windows)]
pub use bluetooth::{
    BluetoothWatchEvent, WINDOWS_BLUETOOTH_SETTINGS_URI, WinRtBluetoothDeviceRecord,
    WinRtBluetoothWatcher, WinRtGuard, enumerate_winrt_bluetooth_devices,
    inspect_bluetooth_classic_device, inspect_bluetooth_classic_device_by_address,
    inspect_bluetooth_le_device, inspect_bluetooth_le_device_by_address,
    query_bluetooth_radio_state,
};
#[cfg(windows)]
pub use hid::{HidNativeMetadata, HidReportIdDescriptor, Win32HidDevice, inspect_hid_device_path};
#[cfg(windows)]
pub use lighting::{
    LampArrayDeviceSummary, enumerate_lamp_arrays, set_lamp_array_frame_colors,
    set_lamp_array_static_color,
};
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
