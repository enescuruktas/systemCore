use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;

/// Standardized hardware and system capability identifiers.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Capability {
    /// Reading genuine battery percentage or charge telemetry.
    BatteryRead,
    /// Reading HID Input reports (`HidD_GetInputReport` or read stream).
    HidReportRead,
    /// Writing HID Output reports.
    HidReportWrite,
    /// Reading/writing HID Feature reports.
    HidFeatureReport,
    /// Passive listening to asynchronous HID input traffic.
    HidPassiveMonitor,
    /// Reading or reconstructing HID report descriptors.
    HidDescriptorRead,
    /// Reading raw USB descriptors directly from the USB bus/hub.
    UsbRawDescriptorRead,
    /// Audio endpoint inspection or volume/routing control.
    AudioEndpointInfo,
    /// Bluetooth telemetry exposed via OS stack.
    BluetoothTelemetry,
    /// Firmware version / device metadata inspection (read-only).
    FirmwareInfo,
    /// LED / RGB lighting control.
    RgbControl,
    /// Extensible named capability for specialized hardware features.
    Custom(String),
}

impl fmt::Display for Capability {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BatteryRead => write!(f, "battery_read"),
            Self::HidReportRead => write!(f, "hid_report_read"),
            Self::HidReportWrite => write!(f, "hid_report_write"),
            Self::HidFeatureReport => write!(f, "hid_feature_report"),
            Self::HidPassiveMonitor => write!(f, "hid_passive_monitor"),
            Self::HidDescriptorRead => write!(f, "hid_descriptor_read"),
            Self::UsbRawDescriptorRead => write!(f, "usb_raw_descriptor_read"),
            Self::AudioEndpointInfo => write!(f, "audio_endpoint_info"),
            Self::BluetoothTelemetry => write!(f, "bluetooth_telemetry"),
            Self::FirmwareInfo => write!(f, "firmware_info"),
            Self::RgbControl => write!(f, "rgb_control"),
            Self::Custom(name) => write!(f, "custom:{name}"),
        }
    }
}

/// Explicit distinction between supported, unsupported, access-denied, and unknown capabilities.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum CapabilityState {
    /// Confirmed supported and accessible under current conditions.
    Supported {
        #[serde(skip_serializing_if = "Option::is_none")]
        detail: Option<String>,
    },
    /// Confirmed unsupported by this hardware or transport mode.
    Unsupported { reason: String },
    /// Hardware may support this capability, but OS/driver access was denied.
    AccessDenied { reason: String },
    /// Support has not been verified (e.g., undocumented vendor protocol).
    Unknown { reason: String },
}

impl CapabilityState {
    pub fn supported() -> Self {
        Self::Supported { detail: None }
    }

    pub fn supported_with(detail: impl Into<String>) -> Self {
        Self::Supported {
            detail: Some(detail.into()),
        }
    }

    pub fn unsupported(reason: impl Into<String>) -> Self {
        Self::Unsupported {
            reason: reason.into(),
        }
    }

    pub fn access_denied(reason: impl Into<String>) -> Self {
        Self::AccessDenied {
            reason: reason.into(),
        }
    }

    pub fn unknown(reason: impl Into<String>) -> Self {
        Self::Unknown {
            reason: reason.into(),
        }
    }

    pub fn is_supported(&self) -> bool {
        matches!(self, Self::Supported { .. })
    }
}

impl fmt::Display for CapabilityState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Supported { detail: Some(d) } => write!(f, "Supported ({d})"),
            Self::Supported { detail: None } => write!(f, "Supported"),
            Self::Unsupported { reason } => write!(f, "Unsupported: {reason}"),
            Self::AccessDenied { reason } => write!(f, "AccessDenied: {reason}"),
            Self::Unknown { reason } => write!(f, "Unknown: {reason}"),
        }
    }
}

/// Ordered map of capabilities and their observed/known states.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CapabilityMap {
    entries: BTreeMap<Capability, CapabilityState>,
}

impl CapabilityMap {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set(&mut self, capability: Capability, state: CapabilityState) {
        self.entries.insert(capability, state);
    }

    /// Returns the recorded state, or `Unknown` if the capability has never been evaluated.
    pub fn get(&self, capability: &Capability) -> CapabilityState {
        self.entries.get(capability).cloned().unwrap_or_else(|| {
            CapabilityState::unknown("Capability has not been evaluated for this device")
        })
    }

    pub fn is_supported(&self, capability: &Capability) -> bool {
        self.entries
            .get(capability)
            .is_some_and(CapabilityState::is_supported)
    }

    pub fn entries(&self) -> &BTreeMap<Capability, CapabilityState> {
        &self.entries
    }

    pub fn merge(&mut self, other: CapabilityMap) {
        for (cap, state) in other.entries {
            self.entries.insert(cap, state);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distinguishes_supported_unsupported_access_denied_and_unknown() {
        let mut caps = CapabilityMap::new();
        caps.set(
            Capability::HidDescriptorRead,
            CapabilityState::supported_with("reconstructed"),
        );
        caps.set(
            Capability::HidFeatureReport,
            CapabilityState::unsupported("FeatureReportByteLength is 0"),
        );
        caps.set(
            Capability::HidPassiveMonitor,
            CapabilityState::access_denied("Exclusive OS lock (ERROR_ACCESS_DENIED)"),
        );
        caps.set(
            Capability::BatteryRead,
            CapabilityState::unknown("No verified 2.4GHz protocol"),
        );

        assert!(caps.is_supported(&Capability::HidDescriptorRead));
        assert!(!caps.is_supported(&Capability::HidFeatureReport));
        assert!(matches!(
            caps.get(&Capability::HidFeatureReport),
            CapabilityState::Unsupported { .. }
        ));
        assert!(matches!(
            caps.get(&Capability::HidPassiveMonitor),
            CapabilityState::AccessDenied { .. }
        ));
        assert!(matches!(
            caps.get(&Capability::BatteryRead),
            CapabilityState::Unknown { .. }
        ));
        assert!(matches!(
            caps.get(&Capability::RgbControl),
            CapabilityState::Unknown { .. }
        ));
    }
}
