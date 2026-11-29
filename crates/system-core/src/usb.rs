use crate::device::DescriptorSource;
use serde::{Deserialize, Serialize};
use std::fmt;

/// USB connection operating speed reported by Windows USB Hub IOCTLs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UsbSpeed {
    LowSpeed,
    FullSpeed,
    HighSpeed,
    SuperSpeed,
    SuperSpeedPlus,
    Unknown(u8),
}

impl fmt::Display for UsbSpeed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::LowSpeed => write!(f, "Low Speed (1.5 Mbps)"),
            Self::FullSpeed => write!(f, "Full Speed (12 Mbps)"),
            Self::HighSpeed => write!(f, "High Speed (480 Mbps)"),
            Self::SuperSpeed => write!(f, "SuperSpeed (5 Gbps)"),
            Self::SuperSpeedPlus => write!(f, "SuperSpeed+ (10+ Gbps)"),
            Self::Unknown(v) => write!(f, "Unknown({v})"),
        }
    }
}

/// USB endpoint transfer type decoded from `bmAttributes & 0x03`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UsbTransferType {
    Control,
    Isochronous,
    Bulk,
    Interrupt,
}

impl fmt::Display for UsbTransferType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Control => write!(f, "Control"),
            Self::Isochronous => write!(f, "Isochronous"),
            Self::Bulk => write!(f, "Bulk"),
            Self::Interrupt => write!(f, "Interrupt"),
        }
    }
}

/// USB endpoint direction decoded from `bEndpointAddress & 0x80`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UsbEndpointDirection {
    In,
    Out,
}

impl fmt::Display for UsbEndpointDirection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::In => write!(f, "IN"),
            Self::Out => write!(f, "OUT"),
        }
    }
}

/// Decoded USB Device Descriptor (`bDescriptorType = 0x01`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsbDeviceDescriptorInfo {
    pub bcd_usb: u16,
    pub device_class: u8,
    pub device_subclass: u8,
    pub device_protocol: u8,
    pub max_packet_size_0: u8,
    pub vid: u16,
    pub pid: u16,
    pub bcd_device: u16,
    pub i_manufacturer: u8,
    pub i_product: u8,
    pub i_serial_number: u8,
    pub num_configurations: u8,
}

/// Decoded USB Endpoint Descriptor (`bDescriptorType = 0x05`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsbEndpointDescriptorInfo {
    pub endpoint_address: u8,
    pub endpoint_number: u8,
    pub direction: UsbEndpointDirection,
    pub transfer_type: UsbTransferType,
    pub bm_attributes: u8,
    pub max_packet_size: u16,
    pub interval: u8,
}

/// Sub-descriptor entry declared inside a USB HID Class Descriptor (`bDescriptorType = 0x21`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsbHidClassSubDescriptor {
    pub descriptor_type: u8,
    pub descriptor_length: u16,
}

/// Decoded USB HID Class Descriptor (`bDescriptorType = 0x21`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsbHidClassDescriptorInfo {
    pub bcd_hid: u16,
    pub country_code: u8,
    pub num_descriptors: u8,
    pub sub_descriptors: Vec<UsbHidClassSubDescriptor>,
}

impl UsbHidClassDescriptorInfo {
    /// Returns the declared wire length (`wDescriptorLength`) of the HID Report Descriptor (`0x22`), if present.
    pub fn report_descriptor_wire_length(&self) -> Option<u16> {
        self.sub_descriptors
            .iter()
            .find(|s| s.descriptor_type == 0x22)
            .map(|s| s.descriptor_length)
    }
}

/// Decoded USB Interface Descriptor (`bDescriptorType = 0x04`) with attached HID & Endpoint descriptors.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsbInterfaceDescriptorInfo {
    pub interface_number: u8,
    pub alternate_setting: u8,
    pub num_endpoints: u8,
    pub interface_class: u8,
    pub interface_subclass: u8,
    pub interface_protocol: u8,
    pub class_name: String,
    pub i_interface: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hid_descriptor: Option<UsbHidClassDescriptorInfo>,
    pub endpoints: Vec<UsbEndpointDescriptorInfo>,
    pub class_specific_descriptor_types: Vec<u8>,
}

/// Decoded USB Configuration Descriptor tree (`bDescriptorType = 0x02`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsbConfigurationDescriptorInfo {
    pub configuration_value: u8,
    pub total_length: u16,
    pub num_interfaces: u8,
    pub bm_attributes: u8,
    pub max_power_ma: u16,
    pub interfaces: Vec<UsbInterfaceDescriptorInfo>,
    pub raw_length: usize,
    pub raw_hex: String,
    pub warnings: Vec<String>,
}

/// Result of attempting to fetch a raw wire-level HID Report Descriptor (`0x22`)
/// via `IOCTL_USB_GET_DESCRIPTOR_FROM_NODE_CONNECTION`.
///
/// Explicitly reports OS/driver rejection rather than silently substituting HIDAPI output.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsbRawHidDescriptorAttempt {
    pub interface_number: u8,
    pub expected_wire_length: Option<u16>,
    pub succeeded: bool,
    pub source: DescriptorSource,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub raw_hex: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub raw_bytes: Option<Vec<u8>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// USB Host Controller node discovered via `GUID_DEVINTERFACE_USB_HOST_CONTROLLER`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsbHostControllerInfo {
    pub instance_id: String,
    pub device_path: String,
    pub description: Option<String>,
    pub root_hub_name: Option<String>,
}

/// USB Hub node discovered via `GUID_DEVINTERFACE_USB_HUB`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsbHubInfo {
    pub instance_id: String,
    pub device_path: String,
    pub description: Option<String>,
    pub is_root_hub: bool,
    pub port_count: u8,
    pub access_error: Option<String>,
}

/// Deep USB port connection and descriptor details obtained via Windows USB Hub IOCTLs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsbPortDeviceInfo {
    pub hub_instance_id: String,
    pub hub_path: String,
    pub is_root_hub: bool,
    pub port_number: u32,
    pub connection_status: String,
    pub device_address: u16,
    pub speed: UsbSpeed,
    pub is_hub: bool,
    pub current_configuration_value: u8,
    pub number_of_open_pipes: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub driver_key_name: Option<String>,
    pub supported_usb_protocols: Vec<String>,
    pub device_descriptor: UsbDeviceDescriptorInfo,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub manufacturer_string: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub product_string: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub serial_number_string: Option<String>,
    pub configurations: Vec<UsbConfigurationDescriptorInfo>,
    pub open_pipes: Vec<UsbEndpointDescriptorInfo>,
    pub raw_hid_descriptor_attempts: Vec<UsbRawHidDescriptorAttempt>,
    pub ioctl_notes: Vec<String>,
}

/// Full host USB topology snapshot across host controllers, hubs, and connected devices.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsbTopologySnapshot {
    pub host_controllers: Vec<UsbHostControllerInfo>,
    pub hubs: Vec<UsbHubInfo>,
    pub devices: Vec<UsbPortDeviceInfo>,
}
