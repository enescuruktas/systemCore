use crate::telemetry::TelemetryValue;
use serde::{Deserialize, Serialize};
use std::fmt;

/// Physical transport connecting a peripheral to the host system.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum PhysicalTransport {
    Usb,
    Receiver,
    BluetoothClassic,
    BluetoothLe,
    #[default]
    Unknown,
}

impl fmt::Display for PhysicalTransport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Usb => write!(f, "USB Wired"),
            Self::Receiver => write!(f, "2.4 GHz Receiver"),
            Self::BluetoothClassic => write!(f, "Bluetooth Classic"),
            Self::BluetoothLe => write!(f, "Bluetooth LE"),
            Self::Unknown => write!(f, "Unknown"),
        }
    }
}

/// Logical interface class exposed by an endpoint on a physical device.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InterfaceKind {
    Hid,
    Gatt,
    Audio,
    UsbRaw,
    Unknown,
}

impl fmt::Display for InterfaceKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Hid => write!(f, "HID"),
            Self::Gatt => write!(f, "GATT"),
            Self::Audio => write!(f, "Audio"),
            Self::UsbRaw => write!(f, "USB Raw"),
            Self::Unknown => write!(f, "Unknown"),
        }
    }
}

/// High-level product category used for UI routing and profile scoping.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum DeviceCategory {
    Keyboard,
    Mouse,
    Headset,
    #[default]
    Other,
}

/// Functional role distinguishing user-selectable peripherals from internal OS/hub/service nodes.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum DeviceRole {
    #[default]
    Peripheral,
    InternalSystem,
    HubOrController,
    ServiceNode,
}

impl fmt::Display for DeviceCategory {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Keyboard => write!(f, "Keyboard"),
            Self::Mouse => write!(f, "Mouse"),
            Self::Headset => write!(f, "Headset"),
            Self::Other => write!(f, "Other"),
        }
    }
}

/// OS-level pairing status for wireless/Bluetooth candidates.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PairingState {
    Paired,
    Unpaired,
    PairingRequired,
    #[default]
    Unknown,
}

/// Accessibility state of a discovered endpoint.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EndpointAccessState {
    Accessible,
    AccessDenied,
    Unavailable,
    Busy,
    #[default]
    Unknown,
}

/// Security classification of a hardware or protocol operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OperationClass {
    PassiveDiscovery,
    StandardReadOnly,
    VerifiedActiveQuery,
    TemporaryWrite,
    PersistentWrite,
}

/// User-facing verification state of a capability or protocol match.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum VerificationState {
    Verified,
    Partial,
    #[default]
    Unverified,
}

/// State of the host Bluetooth radio adapter.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BluetoothRadioState {
    On,
    Off,
    Disabled,
    Missing,
    AccessDenied,
    #[default]
    Unknown,
}

/// Normalized outcome of a WinRT GATT service/characteristic operation.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GattCommunicationOutcome {
    Success,
    Unreachable,
    ProtocolError,
    AccessDenied,
    Timeout,
    #[default]
    Unsupported,
}

/// Read-only characteristic property flags reported by GATT metadata.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GattCharacteristicProperties {
    pub read: bool,
    pub write: bool,
    pub write_without_response: bool,
    pub notify: bool,
    pub indicate: bool,
}

/// Metadata summary of a GATT characteristic (no raw payload values).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GattCharacteristicSummary {
    pub uuid: String,
    pub properties: GattCharacteristicProperties,
    pub descriptor_uuids: Vec<String>,
    pub access_outcome: GattCommunicationOutcome,
}

/// Metadata summary of a GATT service.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GattServiceSummary {
    pub uuid: String,
    pub standard_name: Option<String>,
    pub is_standard: bool,
    pub access_outcome: GattCommunicationOutcome,
    pub characteristics: Vec<GattCharacteristicSummary>,
}

/// Allowlisted standard Bluetooth Device Information Service (`0x180A`) fields.
/// Intentionally excludes personal serial numbers (`0x2A25`) from public models.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StandardDeviceInformation {
    pub manufacturer: Option<String>,
    pub model_number: Option<String>,
    pub firmware_revision: Option<String>,
    pub hardware_revision: Option<String>,
    pub pnp_vendor_id_source: Option<u8>,
    pub pnp_vid: Option<u16>,
    pub pnp_pid: Option<u16>,
    pub pnp_version: Option<u16>,
}

/// Result of inspecting a user-selected Bluetooth Classic or LE device using standard OS APIs.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BluetoothInspectionSnapshot {
    pub transport: PhysicalTransport,
    pub paired: PairingState,
    pub connected: Option<bool>,
    pub is_keyboard_candidate: bool,
    pub keyboard_evidence: Vec<String>,
    pub gatt_services: Vec<GattServiceSummary>,
    pub battery_percent: TelemetryValue<u8>,
    pub device_info: Option<StandardDeviceInformation>,
    pub hid_service_present: bool,
    pub hid_access_outcome: Option<GattCommunicationOutcome>,
    pub rfcomm_service_uuids: Vec<String>,
    pub notes: Vec<String>,
}

/// Standard Battery Service UUID (`0x180F`).
pub const BLE_BATTERY_SERVICE_UUID: &str = "0000180f-0000-1000-8000-00805f9b34fb";
/// Standard Battery Level Characteristic UUID (`0x2A19`).
pub const BLE_BATTERY_LEVEL_CHAR_UUID: &str = "00002a19-0000-1000-8000-00805f9b34fb";
/// Standard Device Information Service UUID (`0x180A`).
pub const BLE_DEVICE_INFO_SERVICE_UUID: &str = "0000180a-0000-1000-8000-00805f9b34fb";
/// Standard HID over GATT Service UUID (`0x1812`).
pub const BLE_HID_SERVICE_UUID: &str = "00001812-0000-1000-8000-00805f9b34fb";

/// Normalizes a 16-bit or 128-bit Bluetooth UUID string to lowercase canonical form.
#[must_use]
pub fn normalize_bluetooth_uuid(uuid: &str) -> String {
    let trimmed = uuid.trim().trim_matches(['{', '}']).to_ascii_lowercase();
    let no_prefix = trimmed.strip_prefix("0x").unwrap_or(&trimmed);
    if no_prefix.len() == 4 && no_prefix.bytes().all(|b| b.is_ascii_hexdigit()) {
        format!("0000{no_prefix}-0000-1000-8000-00805f9b34fb")
    } else {
        trimmed
    }
}

/// Validates a Battery Service (`0x180F`) / Battery Level (`0x2A19`) read per BAS 1.1.
///
/// Enforces:
/// - Exact service (`0x180F`) and characteristic (`0x2A19`) UUIDs
/// - `GattCommunicationOutcome::Success`
/// - Exact 1-byte payload in `0..=100` (`0` is valid, `101..=255` and wrong lengths are rejected)
/// - Explicit `Cached` vs `Measured` provenance
/// - Never infers charging state from battery percentage
#[must_use]
pub fn validate_standard_battery_read(
    service_uuid: &str,
    characteristic_uuid: &str,
    status: GattCommunicationOutcome,
    payload: &[u8],
    from_cache: bool,
) -> TelemetryValue<u8> {
    if normalize_bluetooth_uuid(service_uuid) != BLE_BATTERY_SERVICE_UUID {
        return TelemetryValue::unavailable("Rejected battery read: service is not BAS 0x180F");
    }
    if normalize_bluetooth_uuid(characteristic_uuid) != BLE_BATTERY_LEVEL_CHAR_UUID {
        return TelemetryValue::unavailable(
            "Rejected battery read: characteristic is not Battery Level 0x2A19",
        );
    }
    if status != GattCommunicationOutcome::Success {
        return TelemetryValue::unavailable(format!(
            "Standard battery characteristic read failed ({status:?})"
        ));
    }
    if payload.len() != 1 {
        return TelemetryValue::unavailable(format!(
            "Invalid BAS 0x2A19 payload length: expected 1 byte, got {}",
            payload.len()
        ));
    }
    let level = payload[0];
    if level > 100 {
        return TelemetryValue::unavailable(format!(
            "Invalid BAS 0x2A19 battery value {level} (> 100)"
        ));
    }

    if from_cache {
        TelemetryValue::cached(level, "Bluetooth LE Battery Service 0x180F/0x2A19 (cached)")
    } else {
        TelemetryValue::measured(level, "Bluetooth LE Battery Service 0x180F/0x2A19")
    }
}

/// Parses the 7-byte Bluetooth SIG Device Information Service PnP ID (`0x2A50`).
/// Returns `(vendor_id_source, vendor_id, product_id, product_version)`.
#[must_use]
pub fn parse_ble_pnp_id(bytes: &[u8]) -> Option<(u8, u16, u16, u16)> {
    if bytes.len() != 7 {
        return None;
    }
    let source = bytes[0];
    let vid = u16::from_le_bytes([bytes[1], bytes[2]]);
    let pid = u16::from_le_bytes([bytes[3], bytes[4]]);
    let ver = u16::from_le_bytes([bytes[5], bytes[6]]);
    Some((source, vid, pid, ver))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::telemetry::DataProvenance;

    #[test]
    fn validates_bas_battery_boundaries_and_rejects_invalid_values() {
        let zero = validate_standard_battery_read(
            "180F",
            "2A19",
            GattCommunicationOutcome::Success,
            &[0],
            false,
        );
        assert_eq!(zero.value, Some(0));
        assert_eq!(zero.provenance, DataProvenance::Measured);

        let full_cached = validate_standard_battery_read(
            BLE_BATTERY_SERVICE_UUID,
            BLE_BATTERY_LEVEL_CHAR_UUID,
            GattCommunicationOutcome::Success,
            &[100],
            true,
        );
        assert_eq!(full_cached.value, Some(100));
        assert_eq!(full_cached.provenance, DataProvenance::Cached);

        let over_100 = validate_standard_battery_read(
            "180F",
            "2A19",
            GattCommunicationOutcome::Success,
            &[101],
            false,
        );
        assert_eq!(over_100.value, None);
        assert_eq!(over_100.provenance, DataProvenance::Unavailable);

        let empty = validate_standard_battery_read(
            "180F",
            "2A19",
            GattCommunicationOutcome::Success,
            &[],
            false,
        );
        assert_eq!(empty.value, None);

        let multi_byte = validate_standard_battery_read(
            "180F",
            "2A19",
            GattCommunicationOutcome::Success,
            &[50, 0],
            false,
        );
        assert_eq!(multi_byte.value, None);

        let denied = validate_standard_battery_read(
            "180F",
            "2A19",
            GattCommunicationOutcome::AccessDenied,
            &[80],
            false,
        );
        assert_eq!(denied.value, None);

        let wrong_char = validate_standard_battery_read(
            "180F",
            "2A29",
            GattCommunicationOutcome::Success,
            &[80],
            false,
        );
        assert_eq!(wrong_char.value, None);
    }

    #[test]
    fn parses_seven_byte_ble_pnp_id() {
        let parsed = parse_ble_pnp_id(&[0x02, 0x8A, 0x25, 0x0C, 0x01, 0x00, 0x01]);
        assert_eq!(parsed, Some((0x02, 0x258A, 0x010C, 0x0100)));
        assert_eq!(parse_ble_pnp_id(&[0x02, 0x8A]), None);
    }
}
