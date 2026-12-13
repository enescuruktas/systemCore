use crate::capability::CapabilityMap;
use crate::error::{Result, SystemCoreError};
use crate::telemetry::TelemetryValue;
use serde::{Deserialize, Serialize};
use std::fmt;

/// USB / Bluetooth Vendor ID and Product ID pair.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct VidPid {
    pub vid: u16,
    pub pid: u16,
}

impl VidPid {
    pub const fn new(vid: u16, pid: u16) -> Self {
        Self { vid, pid }
    }

    /// Parses a hexadecimal 16-bit ID such as `"0600"`, `"0x0600"`, or `"036c"`.
    pub fn parse_hex_u16(input: &str) -> Result<u16> {
        let trimmed = input.trim();
        let hex = trimmed
            .strip_prefix("0x")
            .or_else(|| trimmed.strip_prefix("0X"))
            .unwrap_or(trimmed);

        if hex.is_empty() || hex.len() > 4 {
            return Err(SystemCoreError::InvalidArgument(format!(
                "Expected 1-4 hex digits for 16-bit hardware ID, got '{input}'"
            )));
        }

        u16::from_str_radix(hex, 16).map_err(|_| {
            SystemCoreError::InvalidArgument(format!("Invalid hexadecimal hardware ID '{input}'"))
        })
    }
}

impl fmt::Display for VidPid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04X}:{:04X}", self.vid, self.pid)
    }
}

/// Bus or subsystem classification of a discovered device.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BusType {
    Usb,
    Hid,
    Bluetooth,
    Audio,
    PnpOther,
    Unknown,
}

impl fmt::Display for BusType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Usb => write!(f, "USB"),
            Self::Hid => write!(f, "HID"),
            Self::Bluetooth => write!(f, "Bluetooth"),
            Self::Audio => write!(f, "Audio"),
            Self::PnpOther => write!(f, "PnP"),
            Self::Unknown => write!(f, "Unknown"),
        }
    }
}

/// High-level functional class of a device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeviceClass {
    UsbDevice,
    HidInterface,
    AudioEndpoint,
    BluetoothDevice,
    Other(String),
}

impl fmt::Display for DeviceClass {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UsbDevice => write!(f, "USB Device"),
            Self::HidInterface => write!(f, "HID Interface"),
            Self::AudioEndpoint => write!(f, "Audio Endpoint"),
            Self::BluetoothDevice => write!(f, "Bluetooth Device"),
            Self::Other(s) => write!(f, "{s}"),
        }
    }
}

/// Provenance of a HID report descriptor so reconstructed OS descriptors
/// are never conflated with raw USB wire descriptors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DescriptorSource {
    /// Verbatim descriptor bytes obtained directly from the USB bus/hub.
    UsbRawDescriptor,
    /// Descriptor bytes reconstructed by Windows HIDAPI from Windows preparsed data.
    WindowsHidApiReconstructed,
    /// Only Win32 `HidP_GetCaps` / value & button capabilities were available; raw descriptor bytes unavailable.
    WindowsPreparsedCapsOnly,
    /// Descriptor could not be read (e.g., access denied or unsupported).
    Unavailable,
}

impl fmt::Display for DescriptorSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UsbRawDescriptor => write!(f, "USB Raw Descriptor (wire-level)"),
            Self::WindowsHidApiReconstructed => {
                write!(f, "Windows HIDAPI Reconstructed (NOT raw USB wire bytes)")
            }
            Self::WindowsPreparsedCapsOnly => write!(f, "Windows HidP_GetCaps Summary Only"),
            Self::Unavailable => write!(f, "Unavailable"),
        }
    }
}

/// Driver metadata obtained from Windows PnP / SetupAPI.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DriverInfo {
    pub description: Option<String>,
    pub provider: Option<String>,
    pub version: Option<String>,
    pub inf_name: Option<String>,
    pub service: Option<String>,
}

/// HID-specific interface metadata and report lengths.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HidInterfaceInfo {
    pub usage_page: u16,
    pub usage: u16,
    pub interface_number: Option<i32>,
    pub input_report_byte_length: u16,
    pub output_report_byte_length: u16,
    pub feature_report_byte_length: u16,
    pub number_input_button_caps: u16,
    pub number_input_value_caps: u16,
    pub number_output_button_caps: u16,
    pub number_output_value_caps: u16,
    pub number_feature_button_caps: u16,
    pub number_feature_value_caps: u16,
    pub descriptor_source: Option<DescriptorSource>,
}

/// Audio endpoint metadata obtained from Windows Core Audio (WASAPI).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioDeviceInfo {
    pub endpoint_id: String,
    pub data_flow: String,
    pub state: String,
    pub interface_friendly_name: Option<String>,
}

/// Bluetooth-specific metadata obtained from Windows PnP/Bluetooth properties.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BluetoothDeviceInfo {
    pub address: Option<String>,
    pub connected: Option<bool>,
    pub battery_percent: TelemetryValue<u8>,
}

/// Normalized hardware device identity discovered on the host system.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceIdentity {
    pub bus_type: BusType,
    pub device_class: DeviceClass,
    pub vid: Option<u16>,
    pub pid: Option<u16>,
    pub manufacturer: Option<String>,
    pub product: Option<String>,
    pub friendly_name: Option<String>,
    pub serial_number: Option<String>,
    pub instance_id: String,
    pub device_path: Option<String>,
    pub parent_instance_id: Option<String>,
    pub container_id: Option<String>,
    pub hardware_ids: Vec<String>,
    pub driver: DriverInfo,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hid: Option<HidInterfaceInfo>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audio: Option<AudioDeviceInfo>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bluetooth: Option<BluetoothDeviceInfo>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub matched_profile: Option<String>,
    pub capabilities: CapabilityMap,
}

impl DeviceIdentity {
    pub fn vid_pid(&self) -> Option<VidPid> {
        match (self.vid, self.pid) {
            (Some(vid), Some(pid)) => Some(VidPid::new(vid, pid)),
            _ => None,
        }
    }

    /// Best human-readable display name available without fabricating values.
    pub fn display_name(&self) -> &str {
        self.product
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                self.friendly_name
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
            })
            .or_else(|| {
                self.driver
                    .description
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
            })
            .unwrap_or(&self.instance_id)
    }
}

/// Filter criteria for narrowing discovered hardware lists.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DeviceFilter {
    pub vid: Option<u16>,
    pub pid: Option<u16>,
    pub bus_type: Option<BusType>,
    pub instance_id_contains: Option<String>,
}

impl DeviceFilter {
    pub fn matches(&self, device: &DeviceIdentity) -> bool {
        if let Some(vid) = self.vid
            && device.vid != Some(vid)
        {
            return false;
        }
        if let Some(pid) = self.pid
            && device.pid != Some(pid)
        {
            return false;
        }
        if let Some(bus) = self.bus_type
            && device.bus_type != bus
        {
            return false;
        }
        if let Some(substr) = &self.instance_id_contains {
            let needle = substr.to_ascii_lowercase();
            if !device.instance_id.to_ascii_lowercase().contains(&needle) {
                return false;
            }
        }
        true
    }
}

/// Extracts `(vid, pid)` from Windows PnP Hardware IDs or Instance IDs.
///
/// Supports standard USB/HID patterns (`VID_0600&PID_036C`) and Bluetooth PnP
/// patterns (`VID&000105D6_PID&000A` or `VID&000205D6_PID&000A`).
pub fn parse_vid_pid_from_pnp_id(pnp_id: &str) -> (Option<u16>, Option<u16>) {
    let upper = pnp_id.to_ascii_uppercase();

    let vid = extract_hex_after(&upper, "VID_", 4).or_else(|| {
        // Bluetooth PnP format: VID&0001XXXX or VID&0002XXXX (last 4 hex digits are VID)
        if let Some(pos) = upper.find("VID&") {
            let tail = &upper[pos + 4..];
            let hex_run: String = tail.chars().take_while(|c| c.is_ascii_hexdigit()).collect();
            if hex_run.len() >= 4 {
                u16::from_str_radix(&hex_run[hex_run.len() - 4..], 16).ok()
            } else {
                None
            }
        } else {
            None
        }
    });

    let pid = extract_hex_after(&upper, "PID_", 4).or_else(|| extract_hex_after(&upper, "PID&", 4));

    (vid, pid)
}

/// Extracts the USB interface number (`MI_03` -> `Some(3)`) from a Windows PnP ID.
pub fn parse_interface_number_from_pnp_id(pnp_id: &str) -> Option<i32> {
    let upper = pnp_id.to_ascii_uppercase();
    let pos = upper.find("MI_")?;
    let tail = &upper[pos + 3..];
    let hex_part: String = tail
        .chars()
        .take(2)
        .take_while(|c| c.is_ascii_hexdigit())
        .collect();
    if hex_part.is_empty() {
        return None;
    }
    i32::from_str_radix(&hex_part, 16).ok()
}

fn extract_hex_after(haystack: &str, marker: &str, digits: usize) -> Option<u16> {
    let mut search_from = 0usize;
    while let Some(rel_pos) = haystack[search_from..].find(marker) {
        let start = search_from + rel_pos + marker.len();
        let tail = &haystack[start..];
        if let Some(slice) = tail.get(..digits)
            && slice.bytes().all(|b| b.is_ascii_hexdigit())
            && let Ok(val) = u16::from_str_radix(slice, 16)
        {
            return Some(val);
        }
        search_from = start;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hex_vid_pid_formats() {
        assert_eq!(VidPid::parse_hex_u16("0600").unwrap(), 0x0600);
        assert_eq!(VidPid::parse_hex_u16("0x036C").unwrap(), 0x036C);
        assert_eq!(VidPid::parse_hex_u16("0X036c").unwrap(), 0x036C);
        assert!(VidPid::parse_hex_u16("").is_err());
        assert!(VidPid::parse_hex_u16("0x10000").is_err());
        assert!(VidPid::parse_hex_u16("ZZZZ").is_err());
    }

    #[test]
    fn extracts_vid_pid_and_mi_from_usb_and_bluetooth_pnp_ids() {
        let usb_id = r"HID\VID_0600&PID_036C&MI_03\SYNTHETIC_0";
        assert_eq!(
            parse_vid_pid_from_pnp_id(usb_id),
            (Some(0x0600), Some(0x036C))
        );
        assert_eq!(parse_interface_number_from_pnp_id(usb_id), Some(3));

        let bt_id =
            r"BTHENUM\{0000111E-0000-1000-8000-00805F9B34FB}_VID&000105D6_PID&000A\SYNTHETIC_1";
        assert_eq!(
            parse_vid_pid_from_pnp_id(bt_id),
            (Some(0x05D6), Some(0x000A))
        );
        assert_eq!(parse_interface_number_from_pnp_id(bt_id), None);

        // Must never panic on non-ASCII UTF-8 bytes after VID_/PID_ markers and must skip false prefix matches.
        assert_eq!(parse_vid_pid_from_pnp_id("VID_éé&PID_üü"), (None, None));
        assert_eq!(
            parse_vid_pid_from_pnp_id(r"INVALID_FOO\VID_0600&PID_036C"),
            (Some(0x0600), Some(0x036C))
        );
    }

    #[test]
    fn filter_matches_expected_devices() {
        let dev = DeviceIdentity {
            bus_type: BusType::Hid,
            device_class: DeviceClass::HidInterface,
            vid: Some(0x0600),
            pid: Some(0x036C),
            manufacturer: Some("THI Headphone".into()),
            product: Some("ULTIMA_2.4G".into()),
            friendly_name: None,
            serial_number: None,
            instance_id: r"HID\VID_0600&PID_036C&MI_03\0".into(),
            device_path: None,
            parent_instance_id: None,
            container_id: None,
            hardware_ids: vec![],
            driver: DriverInfo::default(),
            hid: None,
            audio: None,
            bluetooth: None,
            matched_profile: None,
            capabilities: CapabilityMap::new(),
        };

        let matching = DeviceFilter {
            vid: Some(0x0600),
            pid: Some(0x036C),
            bus_type: Some(BusType::Hid),
            instance_id_contains: Some("mi_03".into()),
        };
        assert!(matching.matches(&dev));

        let wrong_pid = DeviceFilter {
            vid: Some(0x0600),
            pid: Some(0x0001),
            ..Default::default()
        };
        assert!(!wrong_pid.matches(&dev));
    }
}
