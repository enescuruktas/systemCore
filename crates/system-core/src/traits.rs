use crate::capability::CapabilityMap;
use crate::device::{DescriptorSource, DeviceFilter, DeviceIdentity, HidInterfaceInfo};
use crate::error::Result;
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

/// Generic codec trait for encoding/decoding protocol frames cleanly separated from transport I/O.
pub trait ProtocolCodec {
    type Frame;

    fn decode(&self, raw: &[u8]) -> Result<Self::Frame>;
    fn encode(&self, frame: &Self::Frame) -> Result<Vec<u8>>;
}
