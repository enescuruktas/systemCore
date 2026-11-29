use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use system_core::{HidReportKind, Result, SystemCoreError};

const MAX_STATE_STACK_DEPTH: usize = 32;
const MAX_COLLECTION_DEPTH: usize = 64;

/// A single decoded field inside an Input, Output, or Feature HID report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportField {
    pub usage_page: u16,
    pub usages: Vec<u32>,
    pub usage_min: Option<u32>,
    pub usage_max: Option<u32>,
    pub bit_size: u32,
    pub count: u32,
    pub logical_min: i32,
    pub logical_max: i32,
    pub raw_flags: u32,
    pub is_constant: bool,
    pub is_variable: bool,
    pub is_relative: bool,
}

/// Aggregated summary of a single HID report (identified by kind + report_id).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportSummary {
    pub kind: HidReportKind,
    /// `0` when no explicit Report ID tag is present in the descriptor.
    pub report_id: u8,
    pub uses_explicit_report_id: bool,
    pub payload_bit_length: usize,
    pub payload_byte_length: usize,
    /// Windows HID APIs always reserve 1 leading byte for Report ID (`0x00` if implicit).
    pub windows_buffer_length: usize,
    pub fields: Vec<ReportField>,
}

/// A decoded HID Collection entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HidCollection {
    pub collection_type: u8,
    pub collection_type_name: String,
    pub usage_page: u16,
    pub usage: Option<u32>,
    pub depth: usize,
}

/// Complete parsed representation of a USB HID 1.11 Report Descriptor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParsedHidDescriptor {
    pub raw_length: usize,
    pub top_level_usage_page: Option<u16>,
    pub top_level_usage: Option<u32>,
    pub uses_explicit_report_ids: bool,
    pub collections: Vec<HidCollection>,
    pub input_reports: Vec<ReportSummary>,
    pub output_reports: Vec<ReportSummary>,
    pub feature_reports: Vec<ReportSummary>,
    pub warnings: Vec<String>,
}

impl ParsedHidDescriptor {
    /// Returns all distinct Input Report IDs discovered in this descriptor.
    pub fn input_report_ids(&self) -> Vec<u8> {
        self.input_reports.iter().map(|r| r.report_id).collect()
    }

    /// Returns all distinct Output Report IDs discovered in this descriptor.
    pub fn output_report_ids(&self) -> Vec<u8> {
        self.output_reports.iter().map(|r| r.report_id).collect()
    }

    /// Returns all distinct Feature Report IDs discovered in this descriptor.
    pub fn feature_report_ids(&self) -> Vec<u8> {
        self.feature_reports.iter().map(|r| r.report_id).collect()
    }
}

#[derive(Debug, Clone, Default)]
struct GlobalState {
    usage_page: u16,
    logical_min: i32,
    logical_max: i32,
    report_size: u32,
    report_id: Option<u8>,
    report_count: u32,
}

#[derive(Debug, Clone, Default)]
struct LocalState {
    usages: Vec<u32>,
    usage_min: Option<u32>,
    usage_max: Option<u32>,
}

impl LocalState {
    fn clear(&mut self) {
        self.usages.clear();
        self.usage_min = None;
        self.usage_max = None;
    }
}

/// Parses raw USB HID 1.11 report descriptor bytes defensively.
///
/// Never panics on malformed, truncated, or adversarial descriptors.
pub fn parse_hid_report_descriptor(bytes: &[u8]) -> Result<ParsedHidDescriptor> {
    if bytes.is_empty() {
        return Err(SystemCoreError::ProtocolError(
            "HID report descriptor is empty".to_string(),
        ));
    }

    let mut global = GlobalState::default();
    let mut stack: Vec<GlobalState> = Vec::new();
    let mut local = LocalState::default();

    let mut collections = Vec::new();
    let mut collection_depth: usize = 0;
    let mut top_level_usage_page: Option<u16> = None;
    let mut top_level_usage: Option<u32> = None;
    let mut uses_explicit_report_ids = false;
    let mut warnings = Vec::new();

    let mut input_map: BTreeMap<u8, ReportSummary> = BTreeMap::new();
    let mut output_map: BTreeMap<u8, ReportSummary> = BTreeMap::new();
    let mut feature_map: BTreeMap<u8, ReportSummary> = BTreeMap::new();

    let mut offset = 0usize;
    while offset < bytes.len() {
        let prefix = bytes[offset];
        offset += 1;

        // Long item (USB HID 1.11 Section 6.2.2.3)
        if prefix == 0xFE {
            if offset + 2 > bytes.len() {
                return Err(SystemCoreError::ProtocolError(format!(
                    "Truncated HID long item header at byte offset {}",
                    offset - 1
                )));
            }
            let data_size = usize::from(bytes[offset]);
            let long_tag = bytes[offset + 1];
            offset += 2;
            if offset + data_size > bytes.len() {
                return Err(SystemCoreError::ProtocolError(format!(
                    "Truncated HID long item payload (tag 0x{long_tag:02X}, declared {data_size} bytes)"
                )));
            }
            warnings.push(format!(
                "Skipped HID long item tag 0x{long_tag:02X} ({data_size} bytes)"
            ));
            offset += data_size;
            continue;
        }

        // Short item (USB HID 1.11 Section 6.2.2.2)
        let size_code = prefix & 0x03;
        let data_len = match size_code {
            0 => 0,
            1 => 1,
            2 => 2,
            3 => 4,
            _ => unreachable!(),
        };
        let item_type = (prefix >> 2) & 0x03;
        let item_tag = (prefix >> 4) & 0x0F;

        if offset + data_len > bytes.len() {
            return Err(SystemCoreError::ProtocolError(format!(
                "Truncated HID short item at byte offset {}: expected {data_len} payload bytes, only {} remaining",
                offset - 1,
                bytes.len() - offset
            )));
        }

        let payload = &bytes[offset..offset + data_len];
        offset += data_len;

        let uval = decode_unsigned(payload);
        let sval = decode_signed(payload);

        match item_type {
            // Main items
            0 => {
                match item_tag {
                    // Input (8), Output (9), Feature (11)
                    8 | 9 | 11 => {
                        let kind = match item_tag {
                            8 => HidReportKind::Input,
                            9 => HidReportKind::Output,
                            11 => HidReportKind::Feature,
                            _ => unreachable!(),
                        };

                        let report_id = global.report_id.unwrap_or(0);
                        let explicit = global.report_id.is_some();
                        let field_bits = (global.report_size as usize)
                            .checked_mul(global.report_count as usize)
                            .ok_or_else(|| {
                                SystemCoreError::ProtocolError(
                                    "HID report bit size overflow".to_string(),
                                )
                            })?;

                        let field = ReportField {
                            usage_page: global.usage_page,
                            usages: local.usages.clone(),
                            usage_min: local.usage_min,
                            usage_max: local.usage_max,
                            bit_size: global.report_size,
                            count: global.report_count,
                            logical_min: global.logical_min,
                            logical_max: global.logical_max,
                            raw_flags: uval,
                            is_constant: (uval & 0x01) != 0,
                            is_variable: (uval & 0x02) != 0,
                            is_relative: (uval & 0x04) != 0,
                        };

                        let target_map = match kind {
                            HidReportKind::Input => &mut input_map,
                            HidReportKind::Output => &mut output_map,
                            HidReportKind::Feature => &mut feature_map,
                        };

                        let entry = target_map
                            .entry(report_id)
                            .or_insert_with(|| ReportSummary {
                                kind,
                                report_id,
                                uses_explicit_report_id: explicit,
                                payload_bit_length: 0,
                                payload_byte_length: 0,
                                windows_buffer_length: 0,
                                fields: Vec::new(),
                            });

                        entry.payload_bit_length = entry
                            .payload_bit_length
                            .checked_add(field_bits)
                            .ok_or_else(|| {
                                SystemCoreError::ProtocolError(
                                    "Accumulated HID report bit length overflow".to_string(),
                                )
                            })?;
                        entry.payload_byte_length = entry.payload_bit_length.div_ceil(8);
                        entry.windows_buffer_length = entry.payload_byte_length + 1;
                        entry.fields.push(field);
                    }
                    // Collection (10)
                    10 => {
                        if collection_depth >= MAX_COLLECTION_DEPTH {
                            return Err(SystemCoreError::ProtocolError(
                                "HID collection nesting exceeds safety limit".to_string(),
                            ));
                        }
                        let col_type = (uval & 0xFF) as u8;
                        let usage = local.usages.first().copied().or(local.usage_min);
                        if collection_depth == 0 && top_level_usage_page.is_none() {
                            top_level_usage_page = Some(global.usage_page);
                            top_level_usage = usage;
                        }
                        collections.push(HidCollection {
                            collection_type: col_type,
                            collection_type_name: collection_type_name(col_type).to_string(),
                            usage_page: global.usage_page,
                            usage,
                            depth: collection_depth,
                        });
                        collection_depth += 1;
                    }
                    // End Collection (12)
                    12 => {
                        if collection_depth == 0 {
                            return Err(SystemCoreError::ProtocolError(
                                "Unmatched HID End Collection item (depth underflow)".to_string(),
                            ));
                        }
                        collection_depth -= 1;
                    }
                    _ => {
                        warnings.push(format!("Unknown HID Main item tag 0x{item_tag:X}"));
                    }
                }
                // USB HID 1.11: Local items are cleared after every Main item.
                local.clear();
            }
            // Global items
            1 => match item_tag {
                0 => global.usage_page = (uval & 0xFFFF) as u16,
                1 => global.logical_min = sval,
                2 => global.logical_max = sval,
                3..=6 => {
                    // Physical Min/Max, Unit Exponent, Unit — parsed safely, not needed for length math
                }
                7 => global.report_size = uval,
                8 => {
                    if uval == 0 || uval > 0xFF {
                        return Err(SystemCoreError::ProtocolError(format!(
                            "Invalid HID Report ID value: {uval} (must be 1..=255)"
                        )));
                    }
                    global.report_id = Some(uval as u8);
                    uses_explicit_report_ids = true;
                }
                9 => global.report_count = uval,
                10 => {
                    if stack.len() >= MAX_STATE_STACK_DEPTH {
                        return Err(SystemCoreError::ProtocolError(
                            "HID Global Push stack depth exceeds safety limit".to_string(),
                        ));
                    }
                    stack.push(global.clone());
                }
                11 => {
                    global = stack.pop().ok_or_else(|| {
                        SystemCoreError::ProtocolError(
                            "Unmatched HID Global Pop item (stack underflow)".to_string(),
                        )
                    })?;
                }
                _ => {
                    warnings.push(format!("Unknown HID Global item tag 0x{item_tag:X}"));
                }
            },
            // Local items
            2 => match item_tag {
                0 => local.usages.push(uval),
                1 => local.usage_min = Some(uval),
                2 => local.usage_max = Some(uval),
                3..=10 => {
                    // Designator / String / Delimiter local items
                }
                _ => {
                    warnings.push(format!("Unknown HID Local item tag 0x{item_tag:X}"));
                }
            },
            // Reserved item type (3)
            _ => {
                return Err(SystemCoreError::ProtocolError(format!(
                    "Invalid reserved HID item type 3 at byte offset {}",
                    offset - data_len - 1
                )));
            }
        }
    }

    if collection_depth != 0 {
        return Err(SystemCoreError::ProtocolError(format!(
            "Unclosed HID Collection: {collection_depth} collection(s) remained open at EOF"
        )));
    }

    Ok(ParsedHidDescriptor {
        raw_length: bytes.len(),
        top_level_usage_page,
        top_level_usage,
        uses_explicit_report_ids,
        collections,
        input_reports: input_map.into_values().collect(),
        output_reports: output_map.into_values().collect(),
        feature_reports: feature_map.into_values().collect(),
        warnings,
    })
}

fn decode_unsigned(payload: &[u8]) -> u32 {
    match payload.len() {
        0 => 0,
        1 => u32::from(payload[0]),
        2 => u32::from(u16::from_le_bytes([payload[0], payload[1]])),
        4 => u32::from_le_bytes([payload[0], payload[1], payload[2], payload[3]]),
        _ => 0,
    }
}

fn decode_signed(payload: &[u8]) -> i32 {
    match payload.len() {
        0 => 0,
        1 => i32::from(payload[0] as i8),
        2 => i32::from(i16::from_le_bytes([payload[0], payload[1]])),
        4 => i32::from_le_bytes([payload[0], payload[1], payload[2], payload[3]]),
        _ => 0,
    }
}

fn collection_type_name(code: u8) -> &'static str {
    match code {
        0x00 => "Physical",
        0x01 => "Application",
        0x02 => "Logical",
        0x03 => "Report",
        0x04 => "Named Array",
        0x05 => "Usage Switch",
        0x06 => "Usage Modifier",
        0x80..=0xFF => "Vendor-Defined",
        _ => "Reserved",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verified HIDAPI-reconstructed descriptor from Gamepower ULTIMA Interface 3.
    const ULTIMA_IF3_DESCRIPTOR: &[u8] = &[
        0x06, 0x02, 0xFF, // Usage Page (Vendor Defined 0xFF02)
        0x09, 0x02, // Usage (0x02)
        0xA1, 0x01, // Collection (Application)
        0x09, 0x03, //   Usage (0x03)
        0x15, 0x00, //   Logical Minimum (0)
        0x26, 0xFF, 0x00, //   Logical Maximum (255)
        0x75, 0x08, //   Report Size (8)
        0x95, 0x40, //   Report Count (64)
        0x81, 0x00, //   Input (Data, Array, Abs)
        0x09, 0x04, //   Usage (0x04)
        0x15, 0x00, //   Logical Minimum (0)
        0x26, 0xFF, 0x00, //   Logical Maximum (255)
        0x75, 0x08, //   Report Size (8)
        0x95, 0x40, //   Report Count (64)
        0x91, 0x00, //   Output (Data, Array, Abs)
        0xC0, // End Collection
    ];

    #[test]
    fn parses_ultima_interface_3_descriptor_accurately() {
        let parsed = parse_hid_report_descriptor(ULTIMA_IF3_DESCRIPTOR).unwrap();
        assert_eq!(parsed.raw_length, 34);
        assert_eq!(parsed.top_level_usage_page, Some(0xFF02));
        assert_eq!(parsed.top_level_usage, Some(0x0002));
        assert!(!parsed.uses_explicit_report_ids);
        assert_eq!(parsed.collections.len(), 1);
        assert_eq!(parsed.collections[0].collection_type_name, "Application");

        assert_eq!(parsed.input_reports.len(), 1);
        assert_eq!(parsed.input_reports[0].report_id, 0x00);
        assert_eq!(parsed.input_reports[0].payload_byte_length, 64);
        assert_eq!(parsed.input_reports[0].windows_buffer_length, 65);

        assert_eq!(parsed.output_reports.len(), 1);
        assert_eq!(parsed.output_reports[0].report_id, 0x00);
        assert_eq!(parsed.output_reports[0].payload_byte_length, 64);
        assert_eq!(parsed.output_reports[0].windows_buffer_length, 65);

        assert!(parsed.feature_reports.is_empty());
    }

    /// Live HIDAPI-reconstructed 136-byte descriptor captured from Gamepower ULTIMA Interface 4.
    const ULTIMA_IF4_DESCRIPTOR: &[u8] = &[
        0x05, 0x0C, 0x09, 0x01, 0xA1, 0x01, 0x85, 0x03, 0x09, 0xE9, 0x09, 0xEA, 0x09, 0xE2, 0x09,
        0xCD, 0x09, 0xB5, 0x09, 0xB6, 0x09, 0xB3, 0x09, 0xB7, 0x09, 0xCA, 0x09, 0xCB, 0x09, 0xCC,
        0x09, 0xE0, 0x0A, 0x50, 0x01, 0x0A, 0x51, 0x01, 0x09, 0xB0, 0x09, 0xB1, 0x15, 0x00, 0x25,
        0x01, 0x75, 0x01, 0x95, 0x10, 0x81, 0x42, 0x85, 0xBC, 0x06, 0x02, 0xFF, 0x09, 0x01, 0x15,
        0x00, 0x25, 0x01, 0x75, 0x08, 0x95, 0x01, 0x81, 0x02, 0x09, 0x10, 0x15, 0x00, 0x25, 0x01,
        0x75, 0x08, 0x95, 0x0E, 0x81, 0x02, 0x85, 0xFD, 0x09, 0x01, 0x15, 0x00, 0x25, 0x01, 0x75,
        0x08, 0x95, 0x01, 0x81, 0x02, 0x09, 0x10, 0x15, 0x00, 0x25, 0x01, 0x75, 0x08, 0x95, 0x1E,
        0x81, 0x02, 0x85, 0xBC, 0x09, 0x10, 0x15, 0x00, 0x25, 0x01, 0x75, 0x08, 0x95, 0x0F, 0x91,
        0x02, 0x85, 0xFD, 0x09, 0x10, 0x15, 0x00, 0x25, 0x01, 0x75, 0x08, 0x95, 0x1F, 0x91, 0x02,
        0xC0,
    ];

    #[test]
    fn parses_live_ultima_interface_4_descriptor_accurately() {
        let parsed = parse_hid_report_descriptor(ULTIMA_IF4_DESCRIPTOR).unwrap();
        assert_eq!(parsed.raw_length, 136);
        assert_eq!(parsed.top_level_usage_page, Some(0x000C));
        assert_eq!(parsed.top_level_usage, Some(0x0001));
        assert!(parsed.uses_explicit_report_ids);
        assert_eq!(parsed.input_report_ids(), vec![0x03, 0xBC, 0xFD]);
        assert_eq!(parsed.output_report_ids(), vec![0xBC, 0xFD]);
        assert!(parsed.feature_reports.is_empty());

        assert_eq!(parsed.input_reports[0].windows_buffer_length, 3);
        assert_eq!(parsed.input_reports[1].windows_buffer_length, 16);
        assert_eq!(parsed.input_reports[1].fields[0].usage_page, 0xFF02);
        assert_eq!(parsed.input_reports[2].windows_buffer_length, 32);
        assert_eq!(parsed.input_reports[2].fields[0].usage_page, 0xFF02);
    }

    /// Verbatim 99-byte USB wire HID Report Descriptor captured from Gamepower ULTIMA Interface 4
    /// via USBPcap hotplug enumeration (`GET_DESCRIPTOR(HID Report 0x22)`, Frame #59).
    const ULTIMA_IF4_WIRE_DESCRIPTOR: &[u8] = &[
        0x05, 0x0C, 0x09, 0x01, 0xA1, 0x01, 0x85, 0x03, 0x15, 0x00, 0x25, 0x01, 0x09, 0xE9, 0x09,
        0xEA, 0x09, 0xE2, 0x09, 0xCD, 0x09, 0xB5, 0x09, 0xB6, 0x09, 0xB3, 0x09, 0xB7, 0x09, 0xCA,
        0x09, 0xCB, 0x09, 0xCC, 0x09, 0xE0, 0x0A, 0x50, 0x01, 0x0A, 0x51, 0x01, 0x09, 0xB0, 0x09,
        0xB1, 0x75, 0x01, 0x95, 0x10, 0x81, 0x42, 0x06, 0x02, 0xFF, 0x09, 0x01, 0x85, 0xBC, 0x75,
        0x08, 0x95, 0x0F, 0x09, 0x10, 0x81, 0x02, 0x75, 0x08, 0x95, 0x0F, 0x09, 0x10, 0x91, 0x02,
        0x06, 0x02, 0xFF, 0x09, 0x01, 0x85, 0xFD, 0x75, 0x08, 0x95, 0x1F, 0x09, 0x10, 0x81, 0x02,
        0x75, 0x08, 0x95, 0x1F, 0x09, 0x10, 0x91, 0x02, 0xC0,
    ];

    #[test]
    fn wire_99b_and_hidapi_136b_ultima_if4_descriptors_yield_identical_report_surface() {
        let wire = parse_hid_report_descriptor(ULTIMA_IF4_WIRE_DESCRIPTOR).unwrap();
        let hidapi = parse_hid_report_descriptor(ULTIMA_IF4_DESCRIPTOR).unwrap();

        assert_eq!(wire.raw_length, 99);
        assert_eq!(hidapi.raw_length, 136);
        assert_eq!(wire.top_level_usage_page, hidapi.top_level_usage_page);
        assert_eq!(wire.top_level_usage, hidapi.top_level_usage);
        assert_eq!(wire.input_report_ids(), vec![0x03, 0xBC, 0xFD]);
        assert_eq!(wire.input_report_ids(), hidapi.input_report_ids());
        assert_eq!(wire.output_report_ids(), vec![0xBC, 0xFD]);
        assert_eq!(wire.output_report_ids(), hidapi.output_report_ids());
        assert!(wire.feature_reports.is_empty());

        for (w, h) in wire.input_reports.iter().zip(hidapi.input_reports.iter()) {
            assert_eq!(w.report_id, h.report_id);
            assert_eq!(w.payload_byte_length, h.payload_byte_length);
            assert_eq!(w.windows_buffer_length, h.windows_buffer_length);
        }
        for (w, h) in wire.output_reports.iter().zip(hidapi.output_reports.iter()) {
            assert_eq!(w.report_id, h.report_id);
            assert_eq!(w.payload_byte_length, h.payload_byte_length);
            assert_eq!(w.windows_buffer_length, h.windows_buffer_length);
        }
    }

    #[test]
    fn parses_multi_report_explicit_ids_and_lengths() {
        // Synthetic descriptor modeled after Consumer Control + vendor reports 0x03, 0xBC, 0xFD
        let desc: &[u8] = &[
            0x05, 0x0C, // Usage Page (Consumer)
            0x09, 0x01, // Usage (Consumer Control)
            0xA1, 0x01, // Collection (Application)
            0x85, 0x03, //   Report ID (0x03)
            0x75, 0x08, //   Report Size (8)
            0x95, 0x02, //   Report Count (2) -> 2 payload + 1 ID = 3 bytes
            0x81, 0x00, //   Input
            0x85, 0xBC, //   Report ID (0xBC)
            0x75, 0x08, //   Report Size (8)
            0x95, 0x0F, //   Report Count (15) -> 15 payload + 1 ID = 16 bytes
            0x81, 0x02, //   Input
            0x91, 0x02, //   Output
            0x85, 0xFD, //   Report ID (0xFD)
            0x75, 0x08, //   Report Size (8)
            0x95, 0x1F, //   Report Count (31) -> 31 payload + 1 ID = 32 bytes
            0x81, 0x02, //   Input
            0x91, 0x02, //   Output
            0xC0, // End Collection
        ];

        let parsed = parse_hid_report_descriptor(desc).unwrap();
        assert!(parsed.uses_explicit_report_ids);
        assert_eq!(parsed.input_report_ids(), vec![0x03, 0xBC, 0xFD]);
        assert_eq!(parsed.output_report_ids(), vec![0xBC, 0xFD]);
        assert_eq!(parsed.input_reports[0].windows_buffer_length, 3);
        assert_eq!(parsed.input_reports[1].windows_buffer_length, 16);
        assert_eq!(parsed.input_reports[2].windows_buffer_length, 32);
    }

    #[test]
    fn handles_push_pop_and_long_items() {
        let desc: &[u8] = &[
            0x05, 0x01, // Usage Page (Generic Desktop)
            0x09, 0x06, // Usage (Keyboard)
            0xA1, 0x01, // Collection (Application)
            0xA4, // Push
            0x05, 0x07, //   Usage Page (Keyboard/Keypad)
            0x75, 0x08, //   Report Size (8)
            0x95, 0x04, //   Report Count (4)
            0x81, 0x00, //   Input
            0xB4, // Pop -> restores Usage Page 0x01
            0xFE, 0x02, 0x99, 0xAA, 0xBB, // Long item (2 bytes payload)
            0x75, 0x08, // Report Size (8)
            0x95, 0x01, // Report Count (1)
            0xB1, 0x02, // Feature
            0xC0, // End Collection
        ];

        let parsed = parse_hid_report_descriptor(desc).unwrap();
        assert_eq!(parsed.input_reports[0].fields[0].usage_page, 0x0007);
        assert_eq!(parsed.feature_reports[0].fields[0].usage_page, 0x0001);
        assert_eq!(parsed.warnings.len(), 1);
    }

    #[test]
    fn rejects_empty_truncated_and_corrupt_descriptors() {
        // Empty
        assert!(parse_hid_report_descriptor(&[]).is_err());

        // Truncated 2-byte item (0x06 expects 2 bytes, only 1 given)
        assert!(parse_hid_report_descriptor(&[0x06, 0x02]).is_err());

        // Truncated long item
        assert!(parse_hid_report_descriptor(&[0xFE, 0x04, 0x01, 0xAA]).is_err());

        // Unmatched Pop
        assert!(parse_hid_report_descriptor(&[0xB4]).is_err());

        // Unmatched End Collection
        assert!(parse_hid_report_descriptor(&[0xC0]).is_err());

        // Unclosed Collection
        assert!(parse_hid_report_descriptor(&[0x05, 0x01, 0xA1, 0x01]).is_err());

        // Invalid explicit Report ID 0
        assert!(parse_hid_report_descriptor(&[0x85, 0x00]).is_err());

        // Reserved item type 3 (bits 3..2 == 11 -> 0x0C)
        assert!(parse_hid_report_descriptor(&[0x0C]).is_err());

        // Global Push stack overflow (> 32 nested pushes)
        let mut stack_overflow = vec![0xA4u8; 33];
        stack_overflow.push(0xC0);
        assert!(parse_hid_report_descriptor(&stack_overflow).is_err());

        // Collection depth overflow (> 64 nested collections)
        let mut col_overflow = Vec::new();
        for _ in 0..65 {
            col_overflow.extend_from_slice(&[0xA1, 0x01]);
        }
        assert!(parse_hid_report_descriptor(&col_overflow).is_err());
    }
}
