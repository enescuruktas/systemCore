use crate::packet::format_hex;
use system_core::{
    Result, SystemCoreError, UsbConfigurationDescriptorInfo, UsbEndpointDescriptorInfo,
    UsbEndpointDirection, UsbHidClassDescriptorInfo, UsbHidClassSubDescriptor,
    UsbInterfaceDescriptorInfo, UsbTransferType,
};

const DESC_TYPE_CONFIGURATION: u8 = 0x02;
const DESC_TYPE_INTERFACE: u8 = 0x04;
const DESC_TYPE_ENDPOINT: u8 = 0x05;
const DESC_TYPE_HID: u8 = 0x21;

/// Parses a raw USB Configuration Descriptor tree (Configuration + Interfaces + HID Class + Endpoints).
///
/// Treats all bytes as untrusted wire input; validates lengths and bounds defensively.
pub fn parse_usb_configuration_descriptor(raw: &[u8]) -> Result<UsbConfigurationDescriptorInfo> {
    if raw.len() < 9 {
        return Err(SystemCoreError::ProtocolError(format!(
            "USB configuration descriptor too short: expected >= 9 bytes, got {}",
            raw.len()
        )));
    }
    let cfg_len = usize::from(raw[0]);
    let cfg_type = raw[1];
    if cfg_type != DESC_TYPE_CONFIGURATION || cfg_len < 9 || cfg_len > raw.len() {
        return Err(SystemCoreError::ProtocolError(format!(
            "Invalid USB configuration descriptor header: bLength={cfg_len}, bDescriptorType=0x{cfg_type:02X}, buffer={}",
            raw.len()
        )));
    }

    let total_length = u16::from_le_bytes([raw[2], raw[3]]);
    let num_interfaces = raw[4];
    let configuration_value = raw[5];
    let bm_attributes = raw[7];
    let max_power_ma = u16::from(raw[8]) * 2;

    let mut warnings = Vec::new();
    let parse_limit = usize::from(total_length).min(raw.len());
    if usize::from(total_length) > raw.len() {
        warnings.push(format!(
            "Configuration descriptor truncated: wTotalLength={total_length}, buffer={}",
            raw.len()
        ));
    }

    let mut interfaces: Vec<UsbInterfaceDescriptorInfo> = Vec::new();
    let mut offset = cfg_len;

    while offset < parse_limit {
        if offset + 2 > parse_limit {
            warnings.push(format!(
                "Trailing {} byte(s) at offset {offset} too short for USB descriptor header",
                parse_limit - offset
            ));
            break;
        }
        let b_length = usize::from(raw[offset]);
        let b_type = raw[offset + 1];

        if b_length < 2 {
            return Err(SystemCoreError::ProtocolError(format!(
                "Malformed USB sub-descriptor at offset {offset}: bLength={b_length} (< 2)"
            )));
        }
        if offset + b_length > parse_limit {
            warnings.push(format!(
                "Truncated USB sub-descriptor type 0x{b_type:02X} at offset {offset}: declared {b_length} bytes, only {} remaining",
                parse_limit - offset
            ));
            break;
        }

        let slice = &raw[offset..offset + b_length];
        offset += b_length;

        match b_type {
            DESC_TYPE_INTERFACE => {
                if slice.len() < 9 {
                    warnings.push(format!(
                        "Short Interface descriptor ({} bytes < 9)",
                        slice.len()
                    ));
                    continue;
                }
                let class = slice[5];
                interfaces.push(UsbInterfaceDescriptorInfo {
                    interface_number: slice[2],
                    alternate_setting: slice[3],
                    num_endpoints: slice[4],
                    interface_class: class,
                    interface_subclass: slice[6],
                    interface_protocol: slice[7],
                    class_name: usb_class_name(class).to_string(),
                    i_interface: slice[8],
                    hid_descriptor: None,
                    endpoints: Vec::new(),
                    class_specific_descriptor_types: Vec::new(),
                });
            }
            DESC_TYPE_HID => {
                if slice.len() < 9 {
                    warnings.push(format!(
                        "Short HID class descriptor ({} bytes < 9)",
                        slice.len()
                    ));
                    continue;
                }
                let bcd_hid = u16::from_le_bytes([slice[2], slice[3]]);
                let country_code = slice[4];
                let num_descriptors = slice[5];
                let mut sub_descriptors = Vec::new();
                let mut sub_off = 6usize;
                for _ in 0..num_descriptors {
                    if sub_off + 3 > slice.len() {
                        warnings.push("HID class descriptor sub-descriptor list truncated".into());
                        break;
                    }
                    let sub_type = slice[sub_off];
                    let sub_len = u16::from_le_bytes([slice[sub_off + 1], slice[sub_off + 2]]);
                    sub_descriptors.push(UsbHidClassSubDescriptor {
                        descriptor_type: sub_type,
                        descriptor_length: sub_len,
                    });
                    sub_off += 3;
                }
                if let Some(iface) = interfaces.last_mut() {
                    iface.hid_descriptor = Some(UsbHidClassDescriptorInfo {
                        bcd_hid,
                        country_code,
                        num_descriptors,
                        sub_descriptors,
                    });
                } else {
                    warnings
                        .push("Orphan HID class descriptor before any Interface descriptor".into());
                }
            }
            DESC_TYPE_ENDPOINT => {
                if slice.len() < 7 {
                    warnings.push(format!(
                        "Short Endpoint descriptor ({} bytes < 7)",
                        slice.len()
                    ));
                    continue;
                }
                let ep = decode_endpoint_bytes(slice)?;
                if let Some(iface) = interfaces.last_mut() {
                    iface.endpoints.push(ep);
                } else {
                    warnings
                        .push("Orphan Endpoint descriptor before any Interface descriptor".into());
                }
            }
            other => {
                if let Some(iface) = interfaces.last_mut() {
                    iface.class_specific_descriptor_types.push(other);
                }
            }
        }
    }

    Ok(UsbConfigurationDescriptorInfo {
        configuration_value,
        total_length,
        num_interfaces,
        bm_attributes,
        max_power_ma,
        interfaces,
        raw_length: raw.len(),
        raw_hex: format_hex(raw),
        warnings,
    })
}

/// Decodes a 7-byte USB Endpoint Descriptor (`0x05`) into structured fields defensively.
pub fn decode_endpoint_bytes(slice: &[u8]) -> Result<UsbEndpointDescriptorInfo> {
    if slice.len() < 7 {
        return Err(SystemCoreError::ProtocolError(format!(
            "USB endpoint descriptor too short: expected >= 7 bytes, got {}",
            slice.len()
        )));
    }
    let addr = slice[2];
    let attrs = slice[3];
    let max_pkt = u16::from_le_bytes([slice[4], slice[5]]);
    let interval = slice[6];
    let direction = if (addr & 0x80) != 0 {
        UsbEndpointDirection::In
    } else {
        UsbEndpointDirection::Out
    };
    let transfer_type = match attrs & 0x03 {
        0 => UsbTransferType::Control,
        1 => UsbTransferType::Isochronous,
        2 => UsbTransferType::Bulk,
        _ => UsbTransferType::Interrupt,
    };

    Ok(UsbEndpointDescriptorInfo {
        endpoint_address: addr,
        endpoint_number: addr & 0x0F,
        direction,
        transfer_type,
        bm_attributes: attrs,
        max_packet_size: max_pkt,
        interval,
    })
}

/// Maps standard USB-IF class codes to human-readable names.
pub fn usb_class_name(class: u8) -> &'static str {
    match class {
        0x00 => "Defined at Interface",
        0x01 => "Audio",
        0x02 => "Communications (CDC)",
        0x03 => "HID",
        0x05 => "Physical",
        0x06 => "Image",
        0x07 => "Printer",
        0x08 => "Mass Storage",
        0x09 => "Hub",
        0x0A => "CDC-Data",
        0x0B => "Smart Card",
        0x0E => "Video",
        0x10 => "Audio/Video",
        0xE0 => "Wireless Controller",
        0xEF => "Miscellaneous",
        0xFE => "Application Specific",
        0xFF => "Vendor Specific",
        _ => "Other",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_composite_hid_configuration_descriptor_with_hid_class_and_endpoints() {
        // Synthetic Config(9) + IF3 HID(9) + HID Class(9, report len 34) + EP IN(7) + EP OUT(7) = 41 bytes
        let raw: &[u8] = &[
            // Configuration descriptor
            0x09, 0x02, 41, 0x00, 0x01, 0x01, 0x00, 0x80, 0x32, // Interface 3 (HID)
            0x09, 0x04, 0x03, 0x00, 0x02, 0x03, 0x00, 0x00, 0x00,
            // HID Class descriptor (bcdHID=0x0111, Report descriptor 0x22 len=34)
            0x09, 0x21, 0x11, 0x01, 0x00, 0x01, 0x22, 34, 0x00,
            // Endpoint 0x83 IN Interrupt 64B interval 1ms
            0x07, 0x05, 0x83, 0x03, 0x40, 0x00, 0x01,
            // Endpoint 0x04 OUT Interrupt 64B interval 1ms
            0x07, 0x05, 0x04, 0x03, 0x40, 0x00, 0x01,
        ];

        let cfg = parse_usb_configuration_descriptor(raw).unwrap();
        assert_eq!(cfg.total_length, 41);
        assert_eq!(cfg.max_power_ma, 100);
        assert_eq!(cfg.interfaces.len(), 1);
        let iface = &cfg.interfaces[0];
        assert_eq!(iface.interface_number, 3);
        assert_eq!(iface.class_name, "HID");
        assert_eq!(
            iface
                .hid_descriptor
                .as_ref()
                .and_then(|h| h.report_descriptor_wire_length()),
            Some(34)
        );
        assert_eq!(iface.endpoints.len(), 2);
        assert_eq!(iface.endpoints[0].direction, UsbEndpointDirection::In);
        assert_eq!(iface.endpoints[0].transfer_type, UsbTransferType::Interrupt);
        assert_eq!(iface.endpoints[0].max_packet_size, 64);
        assert_eq!(iface.endpoints[1].direction, UsbEndpointDirection::Out);
    }

    #[test]
    fn rejects_empty_malformed_and_zero_length_usb_descriptors() {
        assert!(parse_usb_configuration_descriptor(&[]).is_err());
        assert!(parse_usb_configuration_descriptor(&[0x09, 0x01, 0, 0, 0, 0, 0, 0, 0]).is_err());
        // Sub-descriptor with bLength=0 must error, never infinite-loop!
        let bad_loop = &[
            0x09, 0x02, 11, 0x00, 0x01, 0x01, 0x00, 0x80, 0x32, 0x00, 0x04,
        ];
        assert!(parse_usb_configuration_descriptor(bad_loop).is_err());

        // Short endpoint slice must error rather than panic.
        assert!(decode_endpoint_bytes(&[0x07, 0x05, 0x81]).is_err());
        assert!(decode_endpoint_bytes(&[]).is_err());

        // Truncated configuration descriptor with orphan endpoint emits warnings cleanly without panicking.
        let orphan_and_trunc: &[u8] = &[
            0x09, 0x02, 25, 0x00, 0x01, 0x01, 0x00, 0x80,
            0x32, // Config declares 25B, only 18B provided
            0x07, 0x05, 0x81, 0x03, 0x40, 0x00, 0x01, // Orphan EP before any Interface
            0x09, 0x04, // Truncated Interface (declares 9B, only 2B left)
        ];
        let parsed = parse_usb_configuration_descriptor(orphan_and_trunc).unwrap();
        assert!(parsed.interfaces.is_empty());
        assert!(parsed.warnings.len() >= 3);
    }
}
