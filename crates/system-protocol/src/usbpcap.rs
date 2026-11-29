use crate::hid_descriptor::{ParsedHidDescriptor, parse_hid_report_descriptor};
use crate::packet::format_hex;
use crate::research::{ResearchSession, TransferDirection, make_research_packet};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use system_core::{Result, SystemCoreError};

/// PCAP link-layer type for USBPcap captures (`LINKTYPE_USBPCAP`).
pub const LINKTYPE_USBPCAP: u32 = 249;

/// USB transfer types in USBPcap pseudoheader.
pub const USBPCAP_TRANSFER_ISOCHRONOUS: u8 = 0x00;
pub const USBPCAP_TRANSFER_INTERRUPT: u8 = 0x01;
pub const USBPCAP_TRANSFER_CONTROL: u8 = 0x02;
pub const USBPCAP_TRANSFER_BULK: u8 = 0x03;

/// `USBD_STATUS_SUCCESS`
pub const USBD_STATUS_SUCCESS: u32 = 0x0000_0000;
/// `USBD_STATUS_STALL_PID`
pub const USBD_STATUS_STALL_PID: u32 = 0xC000_0004;
/// `USBD_STATUS_CANCELED`
pub const USBD_STATUS_CANCELED: u32 = 0xC001_0000;
/// `USBD_STATUS_INVALID_PARAMETER`
pub const USBD_STATUS_INVALID_PARAMETER: u32 = 0x8000_0300;

/// Parsed 8-byte USB Control Setup packet (`bmRequestType`..`wLength`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsbControlSetup {
    pub bm_request_type: u8,
    pub b_request: u8,
    pub w_value: u16,
    pub w_index: u16,
    pub w_length: u16,
}

impl UsbControlSetup {
    pub fn parse(bytes: &[u8]) -> Option<Self> {
        if bytes.len() < 8 {
            return None;
        }
        Some(Self {
            bm_request_type: bytes[0],
            b_request: bytes[1],
            w_value: u16::from_le_bytes([bytes[2], bytes[3]]),
            w_index: u16::from_le_bytes([bytes[4], bytes[5]]),
            w_length: u16::from_le_bytes([bytes[6], bytes[7]]),
        })
    }

    pub fn is_device_to_host(&self) -> bool {
        (self.bm_request_type & 0x80) != 0
    }

    pub fn request_type_bits(&self) -> u8 {
        (self.bm_request_type >> 5) & 0x03
    }

    pub fn is_vendor(&self) -> bool {
        self.request_type_bits() == 2
    }

    pub fn is_class(&self) -> bool {
        self.request_type_bits() == 1
    }

    pub fn is_get_hid_report_descriptor(&self) -> bool {
        self.bm_request_type == 0x81 && self.b_request == 0x06 && (self.w_value >> 8) == 0x22
    }

    pub fn is_get_device_descriptor(&self) -> bool {
        self.bm_request_type == 0x80 && self.b_request == 0x06 && (self.w_value >> 8) == 0x01
    }
}

/// A single decoded USBPcap URB frame from a `.pcap` file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsbPcapFrame {
    pub frame_number: u64,
    pub timestamp_us: u64,
    pub header_len: u16,
    pub irp_id: u64,
    pub usbd_status: u32,
    pub urb_function: u16,
    pub irp_info: u8,
    pub bus_id: u16,
    pub device_address: u16,
    pub endpoint: u8,
    pub transfer_type: u8,
    pub declared_data_len: u32,
    pub control_stage: Option<u8>,
    pub payload: Vec<u8>,
}

impl UsbPcapFrame {
    /// `true` when IRP travels `PDO -> FDO` (completion / device-to-host response).
    pub fn is_completion(&self) -> bool {
        (self.irp_info & 0x01) != 0
    }

    pub fn is_success(&self) -> bool {
        self.usbd_status == USBD_STATUS_SUCCESS
    }
}

/// Verbatim wire HID Report Descriptor (`0x22`) extracted directly from USBPcap frames.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtractedWireHidDescriptor {
    pub frame_number: u64,
    pub bus_id: u16,
    pub device_address: u16,
    pub interface_number: u8,
    pub byte_length: usize,
    pub hex: String,
    pub bytes: Vec<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parsed: Option<ParsedHidDescriptor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parse_error: Option<String>,
}

/// Complete pure-Rust dissection result from a `LINKTYPE_USBPCAP` `.pcap` buffer.
#[derive(Debug, Clone)]
pub struct NativeUsbPcapDissection {
    pub total_frames: usize,
    pub resolved_device_addresses: Vec<(u16, u16)>,
    pub wire_hid_descriptors: Vec<ExtractedWireHidDescriptor>,
    pub control_transfer_summary: Vec<String>,
    pub skipped_error_data_frames: usize,
    pub session: ResearchSession,
}

/// Checks whether a byte slice starts with a valid classic PCAP header using `LINKTYPE_USBPCAP` (249).
pub fn is_usbpcap_pcap(bytes: &[u8]) -> bool {
    parse_pcap_global_header(bytes)
        .map(|(_, _, network)| network == LINKTYPE_USBPCAP)
        .unwrap_or(false)
}

/// Parses all USBPcap frames from a raw `.pcap` byte buffer defensively.
pub fn parse_usbpcap_frames(bytes: &[u8]) -> Result<Vec<UsbPcapFrame>> {
    let (little_endian, nanosecond_ts, network) = parse_pcap_global_header(bytes)?;
    if network != LINKTYPE_USBPCAP {
        return Err(SystemCoreError::ProtocolError(format!(
            "Unsupported PCAP linktype {network} (expected LINKTYPE_USBPCAP = {LINKTYPE_USBPCAP})"
        )));
    }

    let read_u32 = |slice: &[u8]| -> u32 {
        let arr = [slice[0], slice[1], slice[2], slice[3]];
        if little_endian {
            u32::from_le_bytes(arr)
        } else {
            u32::from_be_bytes(arr)
        }
    };

    let mut frames = Vec::new();
    let mut offset = 24usize;
    let mut frame_no = 1u64;

    while offset + 16 <= bytes.len() {
        let ts_sec = u64::from(read_u32(&bytes[offset..offset + 4]));
        let ts_sub = u64::from(read_u32(&bytes[offset + 4..offset + 8]));
        let incl_len = read_u32(&bytes[offset + 8..offset + 12]) as usize;
        offset += 16;

        let end = offset.checked_add(incl_len).ok_or_else(|| {
            SystemCoreError::ProtocolError(format!(
                "PCAP packet #{frame_no} length overflow ({incl_len} bytes)"
            ))
        })?;
        if end > bytes.len() {
            return Err(SystemCoreError::ProtocolError(format!(
                "Truncated PCAP packet #{frame_no}: declared {incl_len} bytes, only {} remaining",
                bytes.len() - offset
            )));
        }

        let pkt = &bytes[offset..end];
        offset = end;

        if pkt.len() < 27 {
            frame_no += 1;
            continue;
        }

        let header_len = u16::from_le_bytes([pkt[0], pkt[1]]);
        let header_len_usize = usize::from(header_len);
        if header_len_usize < 27 || header_len_usize > pkt.len() {
            frame_no += 1;
            continue;
        }

        let irp_id = u64::from_le_bytes([
            pkt[2], pkt[3], pkt[4], pkt[5], pkt[6], pkt[7], pkt[8], pkt[9],
        ]);
        let usbd_status = u32::from_le_bytes([pkt[10], pkt[11], pkt[12], pkt[13]]);
        let urb_function = u16::from_le_bytes([pkt[14], pkt[15]]);
        let irp_info = pkt[16];
        let bus_id = u16::from_le_bytes([pkt[17], pkt[18]]);
        let device_address = u16::from_le_bytes([pkt[19], pkt[20]]);
        let endpoint = pkt[21];
        let transfer_type = pkt[22];
        let declared_data_len = u32::from_le_bytes([pkt[23], pkt[24], pkt[25], pkt[26]]);
        let control_stage = if transfer_type == USBPCAP_TRANSFER_CONTROL && header_len_usize >= 28 {
            Some(pkt[27])
        } else {
            None
        };

        let avail_payload = &pkt[header_len_usize..];
        let payload_len = avail_payload.len().min(declared_data_len as usize);
        let payload = avail_payload[..payload_len].to_vec();

        let sub_us = if nanosecond_ts { ts_sub / 1000 } else { ts_sub };
        let timestamp_us = ts_sec.saturating_mul(1_000_000).saturating_add(sub_us);

        frames.push(UsbPcapFrame {
            frame_number: frame_no,
            timestamp_us,
            header_len,
            irp_id,
            usbd_status,
            urb_function,
            irp_info,
            bus_id,
            device_address,
            endpoint,
            transfer_type,
            declared_data_len,
            control_stage,
            payload,
        });
        frame_no += 1;
    }

    if offset < bytes.len() {
        return Err(SystemCoreError::ProtocolError(format!(
            "Truncated PCAP packet record header at byte offset {offset}: {} trailing byte(s) (< 16)",
            bytes.len() - offset
        )));
    }

    Ok(frames)
}

/// Dissects a `LINKTYPE_USBPCAP` `.pcap` buffer directly in pure Rust:
/// - Dynamically tracks all `(bus_id, device_address)` pairs matching `vid`/`pid` across hotplugs
///   by inspecting `GET_DESCRIPTOR(DEVICE)` responses.
/// - Correlates USB Control transfers by `irp_id` (immune to interleaved requests) and extracts
///   verbatim wire HID Report Descriptors (`0x22`).
/// - Rejects failed URB completions (`usbd_status != 0`, e.g., Windows zero-filled disconnect buffers)
///   from data packet telemetry.
pub fn dissect_usbpcap_bytes(
    bytes: &[u8],
    source: &str,
    device_address: Option<u16>,
    bus_id: Option<u16>,
    vid: Option<u16>,
    pid: Option<u16>,
) -> Result<NativeUsbPcapDissection> {
    let frames = parse_usbpcap_frames(bytes)?;
    let total_frames = frames.len();

    // Pass 1: resolve all (bus_id, device_address) pairs matching target VID/PID from Device Descriptors.
    let device_filter_requested = device_address.is_some() || vid.is_some() || pid.is_some();
    let resolved_addrs: Vec<(u16, u16)> = match (device_address, vid, pid) {
        (Some(addr), _, _) => vec![(bus_id.unwrap_or(0), addr)],
        (None, Some(_), _) | (None, _, Some(_)) => {
            resolve_addresses_from_frames(&frames, vid, pid, bus_id)
        }
        (None, None, None) => Vec::new(),
    };

    let matches_target = |f: &UsbPcapFrame| -> bool {
        if device_filter_requested {
            if resolved_addrs.is_empty() {
                // Never fall back to unfiltered bus traffic (prevents keyboard/mouse leakage).
                return false;
            }
            resolved_addrs
                .iter()
                .any(|&(b, a)| (b == 0 || b == f.bus_id) && a == f.device_address)
        } else if let Some(b) = bus_id {
            f.bus_id == b
        } else {
            true
        }
    };

    let base_ts_us = frames.first().map(|f| f.timestamp_us).unwrap_or(0);
    let mut session =
        ResearchSession::new(format!("usbpcap-native-{}", frames.len()), source, vid, pid);
    session.notes.push(format!(
        "Dissected natively via pure-Rust LINKTYPE_USBPCAP parser ({total_frames} total frames)."
    ));
    if !resolved_addrs.is_empty() {
        session.notes.push(format!(
            "Dynamically resolved target (bus_id, device_address) pairs: {resolved_addrs:?}"
        ));
    } else if device_filter_requested {
        session.notes.push(
            "Requested VID/PID was not observed in any USB Device Descriptor frame; matched 0 frames to prevent unrelated device leakage."
                .to_string(),
        );
    }

    let mut pending_control: BTreeMap<u64, UsbControlSetup> = BTreeMap::new();
    let mut wire_hid_descriptors = Vec::new();
    let mut control_transfer_summary = Vec::new();
    let mut skipped_error_data_frames = 0usize;
    let mut seq = 1u64;

    for f in &frames {
        if !matches_target(f) {
            continue;
        }
        let elapsed_ms = f.timestamp_us.saturating_sub(base_ts_us) / 1000;

        if f.transfer_type == USBPCAP_TRANSFER_CONTROL {
            if f.control_stage == Some(0) && !f.is_completion() {
                if let Some(setup) = UsbControlSetup::parse(&f.payload) {
                    pending_control.insert(f.irp_id, setup);
                    let out_data = if f.payload.len() > 8 {
                        &f.payload[8..]
                    } else {
                        &[]
                    };
                    let desc = describe_control_setup(&setup);
                    let data_suffix = if !out_data.is_empty() {
                        format!(" out=[{}]", format_hex(out_data))
                    } else {
                        String::new()
                    };
                    control_transfer_summary.push(format!(
                        "Frame #{} [+{elapsed_ms}ms addr={}] REQ {desc}{data_suffix}",
                        f.frame_number, f.device_address
                    ));

                    // Record successful host-to-device control payloads (e.g., SET_REPORT, Vendor OUT).
                    if !out_data.is_empty() && f.is_success() {
                        session.packets.push(make_research_packet(
                            seq,
                            elapsed_ms,
                            TransferDirection::HostToDevice,
                            "usb_control",
                            Some(i32::from(setup.w_index & 0xFF)),
                            Some(f.endpoint),
                            out_data.first().copied(),
                            out_data.to_vec(),
                        ));
                        seq += 1;
                    }
                }
            } else if f.is_completion() {
                let setup = pending_control.remove(&f.irp_id);
                let status_label = format_usbd_status(f.usbd_status);

                if let Some(s) = setup {
                    if s.is_get_hid_report_descriptor() && f.is_success() && !f.payload.is_empty() {
                        let iface = (s.w_index & 0xFF) as u8;
                        let (parsed, parse_error) = match parse_hid_report_descriptor(&f.payload) {
                            Ok(p) => (Some(p), None),
                            Err(e) => (None, Some(e.to_string())),
                        };
                        wire_hid_descriptors.push(ExtractedWireHidDescriptor {
                            frame_number: f.frame_number,
                            bus_id: f.bus_id,
                            device_address: f.device_address,
                            interface_number: iface,
                            byte_length: f.payload.len(),
                            hex: format_hex(&f.payload),
                            bytes: f.payload.clone(),
                            parsed,
                            parse_error,
                        });
                        control_transfer_summary.push(format!(
                            "Frame #{} [+{elapsed_ms}ms addr={}] CAPTURED WIRE HID REPORT DESCRIPTOR IF={iface} ({}B)",
                            f.frame_number,
                            f.device_address,
                            f.payload.len()
                        ));
                    } else {
                        let desc = describe_control_setup(&s);
                        let payload_note = if !f.payload.is_empty() {
                            format!(" data=[{}]", format_hex(&f.payload))
                        } else {
                            String::new()
                        };
                        control_transfer_summary.push(format!(
                            "Frame #{} [+{elapsed_ms}ms addr={}] RSP {desc} status={status_label} ({}B){payload_note}",
                            f.frame_number,
                            f.device_address,
                            f.payload.len()
                        ));

                        // Capture non-standard / HID GET_REPORT / Vendor IN responses as research packets.
                        let is_hid_get_report = s.bm_request_type == 0xA1 && s.b_request == 0x01;
                        if f.is_success()
                            && !f.payload.is_empty()
                            && (s.is_vendor() || is_hid_get_report)
                        {
                            session.packets.push(make_research_packet(
                                seq,
                                elapsed_ms,
                                TransferDirection::DeviceToHost,
                                "usb_control",
                                Some(i32::from(s.w_index & 0xFF)),
                                Some(f.endpoint),
                                f.payload.first().copied(),
                                f.payload.clone(),
                            ));
                            seq += 1;
                        }
                    }
                }
            }
            continue;
        }

        // Interrupt or Bulk data transfers
        if (f.transfer_type == USBPCAP_TRANSFER_INTERRUPT
            || f.transfer_type == USBPCAP_TRANSFER_BULK)
            && !f.payload.is_empty()
        {
            if !f.is_success() {
                skipped_error_data_frames += 1;
                continue;
            }
            let direction = if (f.endpoint & 0x80) != 0 {
                TransferDirection::DeviceToHost
            } else {
                TransferDirection::HostToDevice
            };
            let bus_tag = if f.transfer_type == USBPCAP_TRANSFER_INTERRUPT {
                "usb_interrupt"
            } else {
                "usb_bulk"
            };
            session.packets.push(make_research_packet(
                seq,
                elapsed_ms,
                direction,
                bus_tag,
                None,
                Some(f.endpoint),
                f.payload.first().copied(),
                f.payload.clone(),
            ));
            seq += 1;
        }
    }

    if skipped_error_data_frames > 0 {
        session.notes.push(format!(
            "Filtered out {skipped_error_data_frames} failed Interrupt/Bulk completion frame(s) with non-zero USBD_STATUS (prevents treating Windows zero-filled disconnect buffers as hardware telemetry)."
        ));
    }

    Ok(NativeUsbPcapDissection {
        total_frames,
        resolved_device_addresses: resolved_addrs,
        wire_hid_descriptors,
        control_transfer_summary,
        skipped_error_data_frames,
        session,
    })
}

fn parse_pcap_global_header(bytes: &[u8]) -> Result<(bool, bool, u32)> {
    if bytes.len() < 24 {
        return Err(SystemCoreError::ProtocolError(
            "PCAP buffer shorter than 24-byte global header".to_string(),
        ));
    }
    let magic = [bytes[0], bytes[1], bytes[2], bytes[3]];
    let (little_endian, nanosecond_ts) = match magic {
        [0xD4, 0xC3, 0xB2, 0xA1] => (true, false),
        [0xA1, 0xB2, 0xC3, 0xD4] => (false, false),
        [0x4D, 0x3C, 0xB2, 0xA1] => (true, true),
        [0xA1, 0xB2, 0x3C, 0x4D] => (false, true),
        _ => {
            return Err(SystemCoreError::ProtocolError(format!(
                "Unrecognized PCAP magic bytes: {:02X?}",
                magic
            )));
        }
    };

    let net_bytes = [bytes[20], bytes[21], bytes[22], bytes[23]];
    let network = if little_endian {
        u32::from_le_bytes(net_bytes)
    } else {
        u32::from_be_bytes(net_bytes)
    };
    Ok((little_endian, nanosecond_ts, network))
}

fn resolve_addresses_from_frames(
    frames: &[UsbPcapFrame],
    target_vid: Option<u16>,
    target_pid: Option<u16>,
    target_bus_id: Option<u16>,
) -> Vec<(u16, u16)> {
    let mut pending_dev_desc: BTreeSet<u64> = BTreeSet::new();
    let mut matched: BTreeSet<(u16, u16)> = BTreeSet::new();

    for f in frames {
        if let Some(b) = target_bus_id
            && f.bus_id != b
        {
            continue;
        }
        if f.transfer_type != USBPCAP_TRANSFER_CONTROL {
            continue;
        }
        if f.control_stage == Some(0) && !f.is_completion() {
            if let Some(setup) = UsbControlSetup::parse(&f.payload)
                && setup.is_get_device_descriptor()
            {
                pending_dev_desc.insert(f.irp_id);
            }
        } else if f.is_completion()
            && f.is_success()
            && f.payload.len() >= 18
            && f.payload[0] == 18
            && f.payload[1] == 0x01
            && (pending_dev_desc.remove(&f.irp_id) || f.frame_number <= 8)
        {
            let vid = u16::from_le_bytes([f.payload[8], f.payload[9]]);
            let pid = u16::from_le_bytes([f.payload[10], f.payload[11]]);
            let vid_ok = target_vid.is_none_or(|v| v == vid);
            let pid_ok = target_pid.is_none_or(|p| p == pid);
            if vid_ok && pid_ok {
                matched.insert((f.bus_id, f.device_address));
            }
        }
    }

    matched.into_iter().collect()
}

fn describe_control_setup(s: &UsbControlSetup) -> String {
    if s.is_get_hid_report_descriptor() {
        return format!(
            "GET_DESCRIPTOR(HID Report 0x22) IF={} len={}",
            s.w_index & 0xFF,
            s.w_length
        );
    }
    if s.bm_request_type == 0x80 && s.b_request == 0x06 {
        let dtype = (s.w_value >> 8) as u8;
        let didx = (s.w_value & 0xFF) as u8;
        let dname = match dtype {
            0x01 => "DEVICE",
            0x02 => "CONFIGURATION",
            0x03 => "STRING",
            _ => "OTHER",
        };
        return format!(
            "GET_DESCRIPTOR({dname} idx=0x{didx:02X}) len={}",
            s.w_length
        );
    }
    if s.bm_request_type == 0x21 && s.b_request == 0x0A {
        return format!("HID_SET_IDLE IF={}", s.w_index);
    }
    if s.bm_request_type == 0xA1 && s.b_request == 0x01 {
        return format!(
            "HID_GET_REPORT IF={} type={} id=0x{:02X} len={}",
            s.w_index,
            s.w_value >> 8,
            s.w_value & 0xFF,
            s.w_length
        );
    }
    if s.bm_request_type == 0x21 && s.b_request == 0x09 {
        return format!(
            "HID_SET_REPORT IF={} type={} id=0x{:02X} len={}",
            s.w_index,
            s.w_value >> 8,
            s.w_value & 0xFF,
            s.w_length
        );
    }
    if s.is_vendor() {
        let dir = if s.is_device_to_host() { "IN" } else { "OUT" };
        return format!(
            "VENDOR_{dir}(bm=0x{:02X} bReq=0x{:02X} wVal=0x{:04X} wIdx=0x{:04X} wLen={})",
            s.bm_request_type, s.b_request, s.w_value, s.w_index, s.w_length
        );
    }
    format!(
        "CTRL(bm=0x{:02X} bReq=0x{:02X} wVal=0x{:04X} wIdx=0x{:04X} wLen={})",
        s.bm_request_type, s.b_request, s.w_value, s.w_index, s.w_length
    )
}

fn format_usbd_status(status: u32) -> String {
    match status {
        USBD_STATUS_SUCCESS => "SUCCESS".to_string(),
        USBD_STATUS_STALL_PID => "STALL_PID(0xC0000004)".to_string(),
        USBD_STATUS_CANCELED => "CANCELED(0xC0010000)".to_string(),
        USBD_STATUS_INVALID_PARAMETER => "INVALID_PARAMETER(0x80000300)".to_string(),
        other => format!("0x{other:08X}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_pcap(records: &[(&[u8], u32, u32)]) -> Vec<u8> {
        let mut out = Vec::new();
        // Little-endian microsecond PCAP global header, linktype 249 (LINKTYPE_USBPCAP)
        out.extend_from_slice(&0xA1B2C3D4u32.to_le_bytes());
        out.extend_from_slice(&2u16.to_le_bytes());
        out.extend_from_slice(&4u16.to_le_bytes());
        out.extend_from_slice(&0i32.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&65535u32.to_le_bytes());
        out.extend_from_slice(&LINKTYPE_USBPCAP.to_le_bytes());

        for &(pkt, ts_sec, ts_usec) in records {
            out.extend_from_slice(&ts_sec.to_le_bytes());
            out.extend_from_slice(&ts_usec.to_le_bytes());
            out.extend_from_slice(&(pkt.len() as u32).to_le_bytes());
            out.extend_from_slice(&(pkt.len() as u32).to_le_bytes());
            out.extend_from_slice(pkt);
        }
        out
    }

    #[allow(clippy::too_many_arguments)]
    fn build_usbpcap_ctrl(
        irp_id: u64,
        status: u32,
        irp_info: u8,
        bus_id: u16,
        addr: u16,
        endpoint: u8,
        stage: u8,
        payload: &[u8],
    ) -> Vec<u8> {
        let mut pkt = Vec::with_capacity(28 + payload.len());
        pkt.extend_from_slice(&28u16.to_le_bytes());
        pkt.extend_from_slice(&irp_id.to_le_bytes());
        pkt.extend_from_slice(&status.to_le_bytes());
        pkt.extend_from_slice(&0x0008u16.to_le_bytes());
        pkt.push(irp_info);
        pkt.extend_from_slice(&bus_id.to_le_bytes());
        pkt.extend_from_slice(&addr.to_le_bytes());
        pkt.push(endpoint);
        pkt.push(USBPCAP_TRANSFER_CONTROL);
        pkt.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        pkt.push(stage);
        pkt.extend_from_slice(payload);
        pkt
    }

    fn build_usbpcap_int(
        irp_id: u64,
        status: u32,
        irp_info: u8,
        bus_id: u16,
        addr: u16,
        endpoint: u8,
        payload: &[u8],
    ) -> Vec<u8> {
        let mut pkt = Vec::with_capacity(27 + payload.len());
        pkt.extend_from_slice(&27u16.to_le_bytes());
        pkt.extend_from_slice(&irp_id.to_le_bytes());
        pkt.extend_from_slice(&status.to_le_bytes());
        pkt.extend_from_slice(&0x0009u16.to_le_bytes());
        pkt.push(irp_info);
        pkt.extend_from_slice(&bus_id.to_le_bytes());
        pkt.extend_from_slice(&addr.to_le_bytes());
        pkt.push(endpoint);
        pkt.push(USBPCAP_TRANSFER_INTERRUPT);
        pkt.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        pkt.extend_from_slice(payload);
        pkt
    }

    #[test]
    fn dissects_hotplug_vid_pid_interleaved_hid_descriptor_and_filters_error_buffers() {
        // Device descriptor response for VID 0x0600 PID 0x036C on bus 4 addr 12
        let dev_req = build_usbpcap_ctrl(
            0x1001,
            USBD_STATUS_SUCCESS,
            0x00,
            4,
            12,
            0x80,
            0,
            &[0x80, 0x06, 0x00, 0x01, 0x00, 0x00, 0x12, 0x00],
        );
        let dev_rsp = build_usbpcap_ctrl(
            0x1001,
            USBD_STATUS_SUCCESS,
            0x01,
            4,
            12,
            0x80,
            3,
            &[
                18, 0x01, 0x10, 0x01, 0, 0, 0, 64, 0x00, 0x06, 0x6C, 0x03, 0x00, 0x01, 1, 2, 3, 1,
            ],
        );

        // GET_DESCRIPTOR(HID Report 0x22) for IF 4 (irp 0x2002)
        let hid_req = build_usbpcap_ctrl(
            0x2002,
            USBD_STATUS_SUCCESS,
            0x00,
            4,
            12,
            0x80,
            0,
            &[0x81, 0x06, 0x00, 0x22, 0x04, 0x00, 0xA3, 0x00],
        );
        // Interleaved unrelated vendor request (irp 0x3003) that STALLs
        let vendor_req = build_usbpcap_ctrl(
            0x3003,
            USBD_STATUS_SUCCESS,
            0x00,
            4,
            12,
            0x80,
            0,
            &[0xC1, 0x81, 0x00, 0x08, 0x00, 0x03, 0x02, 0x00],
        );
        let hid_desc_34: &[u8] = &[
            0x06, 0x02, 0xFF, 0x09, 0x02, 0xA1, 0x01, 0x09, 0x03, 0x15, 0x00, 0x26, 0xFF, 0x00,
            0x75, 0x08, 0x95, 0x40, 0x81, 0x00, 0x09, 0x04, 0x15, 0x00, 0x26, 0xFF, 0x00, 0x75,
            0x08, 0x95, 0x40, 0x91, 0x00, 0xC0,
        ];
        let hid_rsp = build_usbpcap_ctrl(
            0x2002,
            USBD_STATUS_SUCCESS,
            0x01,
            4,
            12,
            0x80,
            3,
            hid_desc_34,
        );
        let vendor_rsp =
            build_usbpcap_ctrl(0x3003, USBD_STATUS_STALL_PID, 0x01, 4, 12, 0x80, 3, &[]);

        // Failed zero-filled Interrupt IN (disconnect artifact) must be filtered out!
        let bad_int = build_usbpcap_int(
            0x4004,
            USBD_STATUS_INVALID_PARAMETER,
            0x01,
            4,
            12,
            0x82,
            &[0u8; 32],
        );
        // Valid Interrupt IN packet must be preserved
        let good_int = build_usbpcap_int(
            0x4005,
            USBD_STATUS_SUCCESS,
            0x01,
            4,
            12,
            0x82,
            &[0x03, 0x01, 0x00],
        );
        // Unrelated keyboard on addr 5 must be excluded
        let kbd_int = build_usbpcap_int(
            0x9999,
            USBD_STATUS_SUCCESS,
            0x01,
            4,
            5,
            0x81,
            &[0x00, 0x00, 0x04, 0x00, 0x00, 0x00, 0x00, 0x00],
        );

        let pcap = build_pcap(&[
            (&dev_req, 100, 0),
            (&dev_rsp, 100, 1000),
            (&hid_req, 100, 2000),
            (&vendor_req, 100, 3000),
            (&hid_rsp, 100, 4000),
            (&vendor_rsp, 100, 5000),
            (&bad_int, 101, 0),
            (&good_int, 101, 5000),
            (&kbd_int, 101, 6000),
        ]);

        assert!(is_usbpcap_pcap(&pcap));
        let report =
            dissect_usbpcap_bytes(&pcap, "test.pcap", None, None, Some(0x0600), Some(0x036C))
                .unwrap();

        assert_eq!(report.resolved_device_addresses, vec![(4, 12)]);
        assert_eq!(report.wire_hid_descriptors.len(), 1);
        assert_eq!(report.wire_hid_descriptors[0].interface_number, 4);
        assert_eq!(report.wire_hid_descriptors[0].byte_length, 34);
        assert!(report.wire_hid_descriptors[0].parsed.is_some());
        assert_eq!(report.skipped_error_data_frames, 1);
        assert_eq!(report.session.packets.len(), 1);
        assert_eq!(report.session.packets[0].bytes, vec![0x03, 0x01, 0x00]);
    }

    #[test]
    fn rejects_truncated_or_non_usbpcap_buffers() {
        assert!(!is_usbpcap_pcap(&[0u8; 8]));
        assert!(parse_usbpcap_frames(&[0u8; 8]).is_err());

        // Valid magic, wrong linktype (Ethernet = 1)
        let mut eth = vec![0u8; 24];
        eth[0..4].copy_from_slice(&0xA1B2C3D4u32.to_le_bytes());
        eth[20..24].copy_from_slice(&1u32.to_le_bytes());
        assert!(!is_usbpcap_pcap(&eth));
        assert!(parse_usbpcap_frames(&eth).is_err());

        // Truncated trailing 16-byte record header must return error.
        let mut trunc_hdr = build_pcap(&[]);
        trunc_hdr.extend_from_slice(&[0x01, 0x02, 0x03, 0x04, 0x05]);
        assert!(parse_usbpcap_frames(&trunc_hdr).is_err());

        // Truncated packet payload (incl_len larger than remaining bytes) must return error.
        let mut trunc_pkt = build_pcap(&[]);
        trunc_pkt.extend_from_slice(&0u32.to_le_bytes());
        trunc_pkt.extend_from_slice(&0u32.to_le_bytes());
        trunc_pkt.extend_from_slice(&100u32.to_le_bytes());
        trunc_pkt.extend_from_slice(&100u32.to_le_bytes());
        trunc_pkt.extend_from_slice(&[0u8; 10]);
        assert!(parse_usbpcap_frames(&trunc_pkt).is_err());
    }

    #[test]
    fn missing_target_vid_pid_never_leaks_unrelated_usb_devices() {
        let kbd_int = build_usbpcap_int(
            0x9999,
            USBD_STATUS_SUCCESS,
            0x01,
            4,
            5,
            0x81,
            &[0x00, 0x00, 0x04, 0x00, 0x00, 0x00, 0x00, 0x00],
        );
        let pcap = build_pcap(&[(&kbd_int, 100, 0)]);

        let report =
            dissect_usbpcap_bytes(&pcap, "test.pcap", None, None, Some(0x0600), Some(0x036C))
                .unwrap();
        assert!(report.resolved_device_addresses.is_empty());
        assert!(report.session.packets.is_empty());
        assert!(report.control_transfer_summary.is_empty());
        assert!(
            report
                .session
                .notes
                .iter()
                .any(|n| n.contains("prevent unrelated device leakage"))
        );
    }
}
