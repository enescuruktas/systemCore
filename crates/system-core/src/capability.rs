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
    /// Windows Core Audio output volume control.
    AudioVolumeControl,
    /// Windows Core Audio output mute control.
    AudioMuteControl,
    /// Windows Core Audio microphone capture volume control.
    MicVolumeControl,
    /// Windows Core Audio microphone capture mute control.
    MicMuteControl,
    /// Windows HID LampArray dynamic lighting control.
    LampArrayLighting,
    /// Fn-key inversion / Fn Lock control (e.g., HID++ 0x40A3).
    FnLockControl,
    /// Multi-host Easy-Switch channel switching (e.g., HID++ 0x1814).
    HostSwitching,
    /// Shortcut / control customization or software diversion (e.g., HID++ 0x1B04).
    ShortcutCustomization,
    /// OS keyboard layout mode switching (e.g., HID++ 0x4531).
    OsLayoutMode,
    /// Key disabling / restoration control (e.g., HID++ 0x4521).
    KeyDisableControl,
    /// Mouse DPI / sensor sensitivity configuration (e.g., HID++ 0x2201).
    MouseDpiControl,
    /// Bluetooth telemetry exposed via OS stack.
    BluetoothTelemetry,
    /// Firmware version / device metadata inspection (read-only).
    FirmwareInfo,
    /// LED / RGB lighting control.
    RgbControl,
    /// Reading standard GATT services and characteristics.
    GattInspect,
    /// Key remapping (base or Fn layers).
    KeyRemap,
    /// Onboard or local macro management.
    Macros,
    /// Device sleep timer configuration.
    SleepSettings,
    /// Key debounce configuration.
    DebounceSettings,
    /// Side-strip RGB lighting control.
    SideLighting,
    /// Per-key RGB matrix control.
    PerKeyRgb,
    /// Audio-synchronized reactive lighting.
    AudioSyncLighting,
    /// CPU/telemetry reactive lighting.
    CpuReactiveLighting,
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
            Self::AudioVolumeControl => write!(f, "audio_volume_control"),
            Self::AudioMuteControl => write!(f, "audio_mute_control"),
            Self::MicVolumeControl => write!(f, "mic_volume_control"),
            Self::MicMuteControl => write!(f, "mic_mute_control"),
            Self::LampArrayLighting => write!(f, "lamp_array_lighting"),
            Self::FnLockControl => write!(f, "fn_lock_control"),
            Self::HostSwitching => write!(f, "host_switching"),
            Self::ShortcutCustomization => write!(f, "shortcut_customization"),
            Self::OsLayoutMode => write!(f, "os_layout_mode"),
            Self::KeyDisableControl => write!(f, "key_disable_control"),
            Self::MouseDpiControl => write!(f, "mouse_dpi_control"),
            Self::BluetoothTelemetry => write!(f, "bluetooth_telemetry"),
            Self::FirmwareInfo => write!(f, "firmware_info"),
            Self::RgbControl => write!(f, "rgb_control"),
            Self::GattInspect => write!(f, "gatt_inspect"),
            Self::KeyRemap => write!(f, "key_remap"),
            Self::Macros => write!(f, "macros"),
            Self::SleepSettings => write!(f, "sleep_settings"),
            Self::DebounceSettings => write!(f, "debounce_settings"),
            Self::SideLighting => write!(f, "side_lighting"),
            Self::PerKeyRgb => write!(f, "per_key_rgb"),
            Self::AudioSyncLighting => write!(f, "audio_sync_lighting"),
            Self::CpuReactiveLighting => write!(f, "cpu_reactive_lighting"),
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
