use crate::capability::CapabilityMap;
use crate::device::{DescriptorSource, DeviceFilter, DeviceIdentity, HidInterfaceInfo};
use crate::error::Result;
use crate::usb::UsbTransferType;
use serde::{Deserialize, Serialize};
use std::sync::atomic::AtomicBool;
use std::time::Duration;

/// Kind of HID report being read or written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HidReportKind {
    Input,
    Output,
    Feature,
}

/// Abstract hardware discovery provider (Dependency Inversion boundary).
pub trait HardwareDiscoveryProvider: Send + Sync {
    fn discover_all(&self) -> Result<Vec<DeviceIdentity>>;

    fn discover_filtered(&self, filter: &DeviceFilter) -> Result<Vec<DeviceIdentity>> {
        let all = self.discover_all()?;
        Ok(all.into_iter().filter(|d| filter.matches(d)).collect())
    }
}

/// Descriptor payload paired with its exact source/provenance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RawDescriptor {
    pub bytes: Vec<u8>,
    pub source: DescriptorSource,
    pub note: String,
}

/// Abstract HID communication transport supporting timeouts, cancellation,
/// read-only report queries, and descriptor retrieval.
pub trait HidTransport: Send {
    /// Device path or logical identifier for diagnostics.
    fn device_path(&self) -> &str;

    /// Interface capabilities known by the transport layer.
    fn interface_info(&self) -> &HidInterfaceInfo;

    /// Reads an asynchronous HID input report up to `timeout`, respecting `cancel`.
    ///
    /// Returns `Ok(None)` when the read times out cleanly without data,
    /// `Ok(Some(bytes))` when a report arrives, or `Err(Disconnected | Cancelled | AccessDenied | ...)`.
    fn read_input_timeout(
        &mut self,
        timeout: Duration,
        cancel: &AtomicBool,
    ) -> Result<Option<Vec<u8>>>;

    /// Performs a synchronous control transfer `HidD_GetInputReport` for `report_id`.
    fn get_input_report(&mut self, report_id: u8, report_length: usize) -> Result<Vec<u8>>;

    /// Performs a synchronous control transfer `HidD_GetFeature` for `report_id`.
    fn get_feature_report(&mut self, report_id: u8, report_length: usize) -> Result<Vec<u8>>;

    /// Sends an HID Feature report (`HidD_SetFeature`).
    ///
    /// Returns `Ok(())` when the OS accepts the Feature control transfer; Windows
    /// `HidD_SetFeature` returns only a boolean status without reporting transferred
    /// byte counts, so no byte count is fabricated. Must only be invoked for
    /// verified, explicitly permitted operations.
    fn set_feature_report(&mut self, data: &[u8]) -> Result<()>;

    /// Writes an HID Output report. Must only be invoked for verified, explicitly permitted operations.
    fn write_output_report(&mut self, data: &[u8]) -> Result<usize>;

    /// Reads or reconstructs the HID report descriptor along with its provenance.
    fn read_descriptor(&mut self) -> Result<RawDescriptor>;
}

/// Extensible vendor/device profile trait.
///
/// New hardware devices implement this trait and register with `DeviceRegistry`
/// without modifying discovery, transport, or existing device implementations.
pub trait DeviceProfile: Send + Sync {
    /// Stable profile identifier (e.g., `"gamepower.ultima.wireless"`).
    fn profile_id(&self) -> &'static str;

    /// Human-readable device family name.
    fn display_name(&self) -> &'static str;

    /// Returns `true` if this profile applies to the given discovered device.
    fn matches(&self, device: &DeviceIdentity) -> bool;

    /// Enriches the device's capability map using verified hardware knowledge
    /// (never overriding access-denied conditions with false support claims).
    fn evaluate_capabilities(&self, device: &DeviceIdentity) -> CapabilityMap;

    /// Optional research or safety notes attached to inspection and diagnostic exports.
    fn diagnostic_notes(&self, device: &DeviceIdentity) -> Vec<String>;
}

/// Standard 8-byte USB Control Transfer SETUP packet (pure domain model, OS-independent).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsbSetupPacket {
    pub request_type: u8,
    pub request: u8,
    pub value: u16,
    pub index: u16,
    pub length: u16,
}

impl UsbSetupPacket {
    /// Builds a standard HID Class `GET_REPORT` IN control transfer (`bmRequestType = 0xA1`, `bRequest = 0x01`).
    /// `report_type`: `1` = Input, `2` = Output, `3` = Feature.
    #[must_use]
    pub const fn hid_get_report(
        interface_number: u16,
        report_type: u8,
        report_id: u8,
        length: u16,
    ) -> Self {
        Self {
            request_type: 0xA1,
            request: 0x01,
            value: ((report_type as u16) << 8) | (report_id as u16),
            index: interface_number,
            length,
        }
    }

    /// Builds a standard USB `GET_DESCRIPTOR` IN control transfer to an interface (`bmRequestType = 0x81`, `bRequest = 0x06`).
    #[must_use]
    pub const fn interface_get_descriptor(
        interface_number: u16,
        descriptor_type: u8,
        descriptor_index: u8,
        length: u16,
    ) -> Self {
        Self {
            request_type: 0x81,
            request: 0x06,
            value: ((descriptor_type as u16) << 8) | (descriptor_index as u16),
            index: interface_number,
            length,
        }
    }
}

/// Active USB interface descriptor metadata reported by a direct USB transport.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsbInterfaceSettings {
    pub interface_number: u8,
    pub alternate_setting: u8,
    pub num_endpoints: u8,
    pub interface_class: u8,
    pub interface_subclass: u8,
    pub interface_protocol: u8,
}

/// Active USB endpoint/pipe metadata reported by a direct USB transport.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsbPipeInfo {
    pub pipe_id: u8,
    pub pipe_type: UsbTransferType,
    pub max_packet_size: u16,
    pub interval: u8,
}

/// Abstract direct USB transport (e.g. WinUSB or mock) providing exact-length EP0 control
/// transfers and raw pipe I/O with timeout and cancellation support.
pub trait DirectUsbTransport: Send {
    fn device_path(&self) -> &str;
    fn interface_settings(&self) -> Result<UsbInterfaceSettings>;
    fn query_pipes(&self) -> Result<Vec<UsbPipeInfo>>;
    fn control_transfer(
        &mut self,
        setup: UsbSetupPacket,
        buffer: &mut [u8],
        timeout: Duration,
    ) -> Result<usize>;
    fn read_pipe(
        &mut self,
        pipe_id: u8,
        buffer: &mut [u8],
        timeout: Duration,
        cancel: &AtomicBool,
    ) -> Result<Option<usize>>;
    fn write_pipe(
        &mut self,
        pipe_id: u8,
        data: &[u8],
        timeout: Duration,
        cancel: &AtomicBool,
    ) -> Result<usize>;
}

/// Generic codec trait for encoding/decoding protocol frames cleanly separated from transport I/O.
pub trait ProtocolCodec {
    type Frame;

    fn decode(&self, raw: &[u8]) -> Result<Self::Frame>;
    fn encode(&self, frame: &Self::Frame) -> Result<Vec<u8>>;
}
