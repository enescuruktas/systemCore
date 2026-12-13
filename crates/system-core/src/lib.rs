//! Core domain models, capability primitives, error hierarchy, and trait abstractions
//! for SystemCore.
//!
//! This crate intentionally contains no Windows API calls, transport I/O, or vendor logic.

pub mod adapter;
pub mod capability;
pub mod device;
pub mod error;
pub mod hash;
pub mod safety;
pub mod telemetry;
pub mod traits;
pub mod transport;
pub mod usb;

pub use adapter::{
    AdapterActionKind, AdapterPlan, DeviceAdapter, DeviceFingerprint, GattServiceFingerprint,
    HardwareActionOutcome, HardwareActionPlan, HardwareActionRequest, HidReportEntry,
    HidReportSignature, MatchReasonCode, ProtocolEvidenceLevel, ProtocolMatchCandidate,
    ProtocolMatchResult,
};
pub use capability::{Capability, CapabilityMap, CapabilityState};
pub use device::{
    AudioDeviceInfo, BluetoothDeviceInfo, BusType, DescriptorSource, DeviceClass, DeviceFilter,
    DeviceIdentity, DriverInfo, HidInterfaceInfo, VidPid,
};
pub use error::{Result, SystemCoreError};
pub use hash::{sha256, sha256_hex};
pub use safety::{
    CapabilityDecision, EffectScope, PolicyDenialReason, SessionGeneration, WriteApprovalToken,
    current_unix_ms,
};
pub use telemetry::{DataProvenance, TelemetryValue, current_utc_rfc3339};
pub use traits::{
    DeviceProfile, DirectUsbTransport, HardwareDiscoveryProvider, HidReportKind, HidTransport,
    ProtocolCodec, UsbInterfaceSettings, UsbPipeInfo, UsbSetupPacket,
};
pub use transport::{
    BLE_BATTERY_LEVEL_CHAR_UUID, BLE_BATTERY_SERVICE_UUID, BLE_DEVICE_INFO_SERVICE_UUID,
    BLE_HID_SERVICE_UUID, BluetoothInspectionSnapshot, BluetoothRadioState, DeviceCategory,
    DeviceRole, EndpointAccessState, GattCharacteristicProperties, GattCharacteristicSummary,
    GattCommunicationOutcome, GattServiceSummary, InterfaceKind, OperationClass, PairingState,
    PhysicalTransport, StandardDeviceInformation, VerificationState, normalize_bluetooth_uuid,
    parse_ble_pnp_id, validate_standard_battery_read,
};
pub use usb::{
    UsbConfigurationDescriptorInfo, UsbDeviceDescriptorInfo, UsbEndpointDescriptorInfo,
    UsbEndpointDirection, UsbHidClassDescriptorInfo, UsbHidClassSubDescriptor,
    UsbHostControllerInfo, UsbHubInfo, UsbInterfaceDescriptorInfo, UsbPortDeviceInfo,
    UsbRawHidDescriptorAttempt, UsbSpeed, UsbTopologySnapshot, UsbTransferType,
};
