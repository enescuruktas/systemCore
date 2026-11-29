//! Core domain models, capability primitives, error hierarchy, and trait abstractions
//! for SystemCore.
//!
//! This crate intentionally contains no Windows API calls, transport I/O, or vendor logic.

pub mod capability;
pub mod device;
pub mod error;
pub mod telemetry;
pub mod traits;
pub mod usb;

pub use capability::{Capability, CapabilityMap, CapabilityState};
pub use device::{
    AudioDeviceInfo, BluetoothDeviceInfo, BusType, DescriptorSource, DeviceClass, DeviceFilter,
    DeviceIdentity, DriverInfo, HidInterfaceInfo, VidPid,
};
pub use error::{Result, SystemCoreError};
pub use telemetry::{DataProvenance, TelemetryValue};
pub use traits::{
    DeviceProfile, DirectUsbTransport, HardwareDiscoveryProvider, HidReportKind, HidTransport,
    ProtocolCodec, UsbInterfaceSettings, UsbPipeInfo, UsbSetupPacket,
};
pub use usb::{
    UsbConfigurationDescriptorInfo, UsbDeviceDescriptorInfo, UsbEndpointDescriptorInfo,
    UsbEndpointDirection, UsbHidClassDescriptorInfo, UsbHidClassSubDescriptor,
    UsbHostControllerInfo, UsbHubInfo, UsbInterfaceDescriptorInfo, UsbPortDeviceInfo,
    UsbRawHidDescriptorAttempt, UsbSpeed, UsbTopologySnapshot, UsbTransferType,
};
