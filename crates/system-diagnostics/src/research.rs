use crate::hid_diag::{ReportIdGroup, inspect_hid_descriptors};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};
use system_core::telemetry::current_utc_rfc3339;
use system_core::{
    BusType, DescriptorSource, DeviceFilter, HardwareDiscoveryProvider, HidReportKind,
    HidTransport, Result, SystemCoreError,
};
use system_discovery::{WindowsHardwareDiscovery, discover_usb_topology};
use system_protocol::{
    PacketAnalysisReport, ResearchPacket, ResearchSession, TransferDirection, analyze_session,
    analyze_windows_report_bytes, dissect_usbpcap_bytes, format_hex, is_usbpcap_pcap,
    make_research_packet, parse_hex_bytes, parse_hid_report_descriptor,
};
use system_transport::WindowsHidTransport;
use tracing::{info, warn};

/// Discovery status of external USB capture/dissection tools installed on the host.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaptureToolsStatus {
    pub tshark_path: Option<String>,
    pub usbpcap_cmd_path: Option<String>,
    pub wireshark_path: Option<String>,
}

/// Side-by-side comparison between USB wire HID Class Descriptor metadata / raw descriptor attempt
/// and Windows HIDAPI reconstructed report descriptor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HidWireVsHidApiComparison {
    pub interface_number: u8,
    pub usb_wire_declared_length: Option<u16>,
    pub usb_raw_descriptor_available: bool,
    pub usb_raw_descriptor_error: Option<String>,
    pub hidapi_reconstructed_length: Option<usize>,
    pub hidapi_source: Option<DescriptorSource>,
    pub lengths_match: Option<bool>,
    pub bytes_identical: Option<bool>,
    pub assessment: String,
}

/// Kind of controlled probe step.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProbeStepKind {
    GetInputReport,
    GetFeatureReport,
    PassiveListenSlice,
}

/// Controlled, strictly read-only probe step with explicit provenance and bounds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ControlledProbeStep {
    pub name: String,
    pub source_reference: String,
    pub kind: ProbeStepKind,
    pub report_id: u8,
    pub expected_length: usize,
    pub timeout_ms: u64,
    pub max_retries: u8,
}

/// Result of running a controlled read-only probe profile on an interface.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ControlledProbeReport {
    pub profile_name: String,
    pub device_path: String,
    pub interface_number: Option<i32>,
    pub samples_requested: u32,
    pub read_only_enforced: bool,
    pub session: ResearchSession,
    pub analysis: PacketAnalysisReport,
    pub warnings: Vec<String>,
}

/// Locates Wireshark, TShark, and USBPcapCMD on Windows (checking `PATH` and standard
/// installation directories) without modifying system configuration.
pub fn detect_capture_tools() -> CaptureToolsStatus {
    let find_in_path = |exe_name: &str| -> Option<String> {
        let path_var = std::env::var_os("PATH")?;
        for dir in std::env::split_paths(&path_var) {
            let candidate = dir.join(exe_name);
            if candidate.is_file() {
                return Some(candidate.to_string_lossy().into_owned());
            }
        }
        None
    };

    let find_first = |exe_name: &str, candidates: &[&str]| -> Option<String> {
        for c in candidates {
            if Path::new(c).is_file() {
                return Some((*c).to_string());
            }
        }
        find_in_path(exe_name)
    };

    CaptureToolsStatus {
        tshark_path: find_first(
            "tshark.exe",
            &[
                r"C:\Program Files\Wireshark\tshark.exe",
                r"C:\Program Files (x86)\Wireshark\tshark.exe",
            ],
        ),
        usbpcap_cmd_path: find_first(
            "USBPcapCMD.exe",
            &[
                r"C:\Program Files\USBPcap\USBPcapCMD.exe",
                r"C:\Program Files\Wireshark\extcap\USBPcapCMD.exe",
            ],
        ),
        wireshark_path: find_first(
            "Wireshark.exe",
            &[
                r"C:\Program Files\Wireshark\Wireshark.exe",
                r"C:\Program Files (x86)\Wireshark\Wireshark.exe",
            ],
        ),
    }
}

/// Loads a saved `ResearchSession` JSON file from disk.
pub fn load_research_session(path: &Path) -> Result<ResearchSession> {
    let text = fs::read_to_string(path)?;
    serde_json::from_str(&text)
        .map_err(|e| SystemCoreError::ProtocolError(format!("Invalid research session JSON: {e}")))
}

/// Persists a `ResearchSession` as formatted JSON.
pub fn save_research_session(path: &Path, session: &ResearchSession) -> Result<()> {
    let text = serde_json::to_string_pretty(session)
        .map_err(|e| SystemCoreError::ProtocolError(e.to_string()))?;
    fs::write(path, text)?;
    Ok(())
}

/// Compares USB wire descriptors (from USB Hub IOCTLs) against Windows HIDAPI reconstructed descriptors
/// for a target VID/PID.
pub fn compare_usb_wire_vs_hidapi(
    discovery: &WindowsHardwareDiscovery,
    vid: u16,
    pid: u16,
) -> Result<Vec<HidWireVsHidApiComparison>> {
    let usb_topo = discover_usb_topology(Some(vid), Some(pid))?;
    let hid_reports = inspect_hid_descriptors(discovery, Some(vid), Some(pid))?;

    let mut out = Vec::new();
    for dev in &usb_topo.devices {
        for cfg in &dev.configurations {
            for iface in &cfg.interfaces {
                if iface.interface_class != 0x03 {
                    continue;
                }
                let wire_len = iface
                    .hid_descriptor
                    .as_ref()
                    .and_then(|h| h.report_descriptor_wire_length());
                let raw_attempt = dev
                    .raw_hid_descriptor_attempts
                    .iter()
                    .find(|a| a.interface_number == iface.interface_number);
                let hidapi = hid_reports
                    .iter()
                    .find(|h| h.interface_number == Some(i32::from(iface.interface_number)));

                let hidapi_len = hidapi
                    .and_then(|h| h.raw_descriptor_bytes.as_ref())
                    .map(Vec::len);
                let lengths_match = match (wire_len, hidapi_len) {
                    (Some(w), Some(h)) => Some(usize::from(w) == h),
                    _ => None,
                };
                let bytes_identical = match (
                    raw_attempt.and_then(|a| a.raw_bytes.as_ref()),
                    hidapi.and_then(|h| h.raw_descriptor_bytes.as_ref()),
                ) {
                    (Some(raw_b), Some(hid_b)) => Some(raw_b == hid_b),
                    _ => None,
                };

                let assessment = match (bytes_identical, lengths_match, raw_attempt) {
                    (Some(true), _, _) => {
                        "USB wire descriptor and Windows HIDAPI descriptor are byte-for-byte identical."
                            .to_string()
                    }
                    (Some(false), _, _) => {
                        "USB wire descriptor DIFFERS from Windows HIDAPI reconstructed descriptor."
                            .to_string()
                    }
                    (None, Some(true), Some(att)) => format!(
                        "Wire HID class descriptor declares {} bytes, matching HIDAPI length; verbatim wire bytes unavailable via hub IOCTL ({}).",
                        wire_len.unwrap_or(0),
                        att.error.as_deref().unwrap_or("rejected by USB hub stack")
                    ),
                    (None, Some(false), _) => format!(
                        "LENGTH MISMATCH: USB wire HID class descriptor declares {} bytes, while Windows HIDAPI reconstructed {} bytes (proves OS reconstruction differs from raw USB wire descriptor).",
                        wire_len.unwrap_or(0),
                        hidapi_len.unwrap_or(0)
                    ),
                    _ => "Insufficient descriptor data to compare wire vs HIDAPI.".to_string(),
                };

                out.push(HidWireVsHidApiComparison {
                    interface_number: iface.interface_number,
                    usb_wire_declared_length: wire_len,
                    usb_raw_descriptor_available: raw_attempt.is_some_and(|a| a.succeeded),
                    usb_raw_descriptor_error: raw_attempt.and_then(|a| a.error.clone()),
                    hidapi_reconstructed_length: hidapi_len,
                    hidapi_source: hidapi.map(|h| h.descriptor_source),
                    lengths_match,
                    bytes_identical,
                    assessment,
                });
            }
        }
    }

    Ok(out)
}

/// Raw wire HID Report Descriptor (`0x22`) extracted directly from a USBPcap capture.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PcapWireHidDescriptor {
    pub frame_number: u64,
    pub device_address: u16,
    pub interface_number: u8,
    pub byte_length: usize,
    pub hex: String,
    pub bytes: Vec<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parsed: Option<system_protocol::ParsedHidDescriptor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parse_error: Option<String>,
}

/// Complete dissection summary of a USBPcap file dynamically filtered to a target VID/PID.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PcapDissectionReport {
    pub pcap_path: String,
    pub target_vid: Option<u16>,
    pub target_pid: Option<u16>,
    pub resolved_device_addresses: Vec<(u16, u16)>,
    pub wire_hid_descriptors: Vec<PcapWireHidDescriptor>,
    pub control_transfer_summary: Vec<String>,
    pub session: ResearchSession,
    pub analysis: PacketAnalysisReport,
}

/// Validates and normalizes a `.pcap`/`.pcapng`/`.cap` input path before passing it to `tshark`.
fn validate_pcap_input_path(pcap_path: &Path) -> Result<std::path::PathBuf> {
    let canonical = std::fs::canonicalize(pcap_path)
        .map_err(|e| SystemCoreError::InvalidArgument(format!("Invalid pcap input path: {e}")))?;
    if !canonical.is_file() {
        return Err(SystemCoreError::InvalidArgument(
            "pcap input path must reference a regular file".to_string(),
        ));
    }
    let ext_ok = canonical
        .extension()
        .and_then(|s| s.to_str())
        .is_some_and(|e| {
            e.eq_ignore_ascii_case("pcap")
                || e.eq_ignore_ascii_case("pcapng")
                || e.eq_ignore_ascii_case("cap")
        });
    if !ext_ok {
        return Err(SystemCoreError::InvalidArgument(
            "pcap input path must have .pcap, .pcapng, or .cap extension".to_string(),
        ));
    }
    let raw = canonical.to_string_lossy();
    let normalized = raw.strip_prefix(r"\\?\").unwrap_or(&raw);
    if normalized.is_empty() || normalized.starts_with('-') {
        return Err(SystemCoreError::InvalidArgument(
            "pcap input path is invalid for tshark invocation".to_string(),
        ));
    }
    Ok(std::path::PathBuf::from(normalized))
}

/// Dynamically discovers all `(usb.bus_id, usb.device_address)` pairs in a `.pcap`/`.pcapng`
/// file matching `vid` and `pid` across hotplug address changes.
pub fn resolve_pcap_addresses_for_vid_pid(
    pcap_path: &Path,
    vid: u16,
    pid: u16,
) -> Result<Vec<(u16, u16)>> {
    let safe_pcap = validate_pcap_input_path(pcap_path)?;
    let tools = detect_capture_tools();
    let tshark = tools
        .tshark_path
        .ok_or_else(|| SystemCoreError::UnsupportedCapability {
            capability: "tshark_pcap_import".to_string(),
            reason: "Wireshark tshark.exe not found in standard installation paths".to_string(),
        })?;

    let filter = format!("usb.idVendor == 0x{vid:04x} && usb.idProduct == 0x{pid:04x}");
    let output = Command::new(&tshark)
        .args([
            "-r",
            &safe_pcap.to_string_lossy(),
            "-Y",
            &filter,
            "-T",
            "fields",
            "-E",
            "separator=\t",
            "-e",
            "usb.bus_id",
            "-e",
            "usb.device_address",
        ])
        .output()
        .map_err(|e| SystemCoreError::PlatformError {
            operation: "tshark(resolve_vid_pid)".to_string(),
            detail: e.to_string(),
        })?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(SystemCoreError::PlatformError {
            operation: "tshark(resolve_vid_pid)".to_string(),
            detail: format!("tshark exited with {}: {stderr}", output.status),
        });
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut pairs: std::collections::BTreeSet<(u16, u16)> = std::collections::BTreeSet::new();
    for line in stdout.lines() {
        let cols: Vec<&str> = line.split('\t').collect();
        if cols.len() >= 2
            && let (Ok(bus), Ok(addr)) =
                (cols[0].trim().parse::<u16>(), cols[1].trim().parse::<u16>())
        {
            pairs.insert((bus, addr));
        }
    }
    Ok(pairs.into_iter().collect())
}

/// Imports USB/HID traffic from a USBPcap `.pcap` / `.pcapng` capture using `tshark`,
/// filtering strictly to the target USB device (dynamically tracking `VID:PID` across hotplug
/// address changes when `--device-address` is omitted, excluding keyboards/mice/unrelated devices).
pub fn import_usbpcap_via_tshark(
    pcap_path: &Path,
    device_address: Option<u16>,
    bus_id: Option<u16>,
    vid: Option<u16>,
    pid: Option<u16>,
) -> Result<ResearchSession> {
    let report = dissect_usbpcap_via_tshark(pcap_path, device_address, bus_id, vid, pid)?;
    Ok(report.session)
}

/// Full USBPcap dissection: dynamically tracks target VID/PID across device address changes,
/// extracts verbatim wire HID Report Descriptors (`0x22`), catalogs USB Control transfers
/// (`GET_DESCRIPTOR`, `GET_REPORT`, `SET_REPORT`, Vendor EP0), and extracts Interrupt/HID payloads.
///
/// Uses SystemCore's native pure-Rust `LINKTYPE_USBPCAP` `.pcap` dissector whenever possible
/// (accurate `irp_id` correlation, zero external tool dependency, filters out failed `USBD_STATUS`
/// zero-filled disconnect buffers) and falls back to `tshark` for `.pcapng` files.
pub fn dissect_usbpcap_via_tshark(
    pcap_path: &Path,
    device_address: Option<u16>,
    bus_id: Option<u16>,
    vid: Option<u16>,
    pid: Option<u16>,
) -> Result<PcapDissectionReport> {
    if !pcap_path.exists() {
        return Err(SystemCoreError::InvalidArgument(format!(
            "Capture file does not exist: {}",
            pcap_path.display()
        )));
    }

    if let Ok(raw_bytes) = fs::read(pcap_path)
        && is_usbpcap_pcap(&raw_bytes)
    {
        let native = dissect_usbpcap_bytes(
            &raw_bytes,
            &format!("usbpcap:{}", pcap_path.display()),
            device_address,
            bus_id,
            vid,
            pid,
        )?;
        let wire_hid_descriptors = native
            .wire_hid_descriptors
            .into_iter()
            .map(|d| PcapWireHidDescriptor {
                frame_number: d.frame_number,
                device_address: d.device_address,
                interface_number: d.interface_number,
                byte_length: d.byte_length,
                hex: d.hex,
                bytes: d.bytes,
                parsed: d.parsed,
                parse_error: d.parse_error,
            })
            .collect();
        let analysis = analyze_session(&native.session, 500);
        return Ok(PcapDissectionReport {
            pcap_path: pcap_path.display().to_string(),
            target_vid: vid,
            target_pid: pid,
            resolved_device_addresses: native.resolved_device_addresses,
            wire_hid_descriptors,
            control_transfer_summary: native.control_transfer_summary,
            session: native.session,
            analysis,
        });
    }

    let tools = detect_capture_tools();
    let tshark = tools
        .tshark_path
        .ok_or_else(|| SystemCoreError::UnsupportedCapability {
            capability: "tshark_pcap_import".to_string(),
            reason: "Wireshark tshark.exe not found in standard installation paths".to_string(),
        })?;

    let device_filter_requested = device_address.is_some() || vid.is_some() || pid.is_some();
    let resolved_addrs = match (device_address, vid, pid) {
        (Some(addr), _, _) => vec![(bus_id.unwrap_or(0), addr)],
        (None, Some(v), Some(p)) => resolve_pcap_addresses_for_vid_pid(pcap_path, v, p)?,
        _ => Vec::new(),
    };

    if device_filter_requested && resolved_addrs.is_empty() {
        let mut session = ResearchSession::new(
            format!("tshark-empty-{}", current_utc_rfc3339()),
            format!("pcap:{}", pcap_path.display()),
            vid,
            pid,
        );
        session.notes.push(
            "Requested VID/PID did not match any USB device descriptor in the capture; returned 0 frames to prevent unrelated device leakage."
                .to_string(),
        );
        let analysis = analyze_session(&session, 500);
        return Ok(PcapDissectionReport {
            pcap_path: pcap_path.display().to_string(),
            target_vid: vid,
            target_pid: pid,
            resolved_device_addresses: Vec::new(),
            wire_hid_descriptors: Vec::new(),
            control_transfer_summary: Vec::new(),
            session,
            analysis,
        });
    }

    let device_clause = if !resolved_addrs.is_empty() {
        let parts: Vec<String> = resolved_addrs
            .iter()
            .map(|(b, a)| {
                if *b > 0 {
                    format!("(usb.bus_id == {b} && usb.device_address == {a})")
                } else {
                    format!("(usb.device_address == {a})")
                }
            })
            .collect();
        Some(format!("({})", parts.join(" || ")))
    } else {
        bus_id.map(|b| format!("(usb.bus_id == {b})"))
    };

    let mut data_clauses = vec!["(usb.capdata || usbhid.data || usb.data_fragment)".to_string()];
    if let Some(dc) = &device_clause {
        data_clauses.push(dc.clone());
    }
    let data_filter = data_clauses.join(" && ");

    let safe_pcap = validate_pcap_input_path(pcap_path)?;
    let output = Command::new(&tshark)
        .args([
            "-r",
            &safe_pcap.to_string_lossy(),
            "-Y",
            &data_filter,
            "-T",
            "fields",
            "-E",
            "separator=\t",
            "-e",
            "frame.time_relative",
            "-e",
            "usb.endpoint_address",
            "-e",
            "usb.endpoint_address.direction",
            "-e",
            "usb.bInterfaceNumber",
            "-e",
            "usb.capdata",
            "-e",
            "usbhid.data",
            "-e",
            "usb.data_fragment",
            "-e",
            "usb.transfer_type",
        ])
        .output()
        .map_err(|e| SystemCoreError::PlatformError {
            operation: "tshark".to_string(),
            detail: e.to_string(),
        })?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(SystemCoreError::PlatformError {
            operation: "tshark".to_string(),
            detail: format!("tshark exited with {}: {stderr}", output.status),
        });
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut session =
        parse_tshark_tsv_output(&stdout, &format!("pcap:{}", pcap_path.display()), vid, pid);
    session
        .notes
        .push(format!("Imported via tshark display filter: {data_filter}"));
    if !resolved_addrs.is_empty() {
        session.notes.push(format!(
            "Dynamically resolved target (bus_id, device_address) pairs: {resolved_addrs:?}"
        ));
    }

    let (wire_hid_descriptors, control_transfer_summary) =
        extract_control_and_hid_descriptors_via_tshark(
            &tshark,
            pcap_path,
            device_clause.as_deref(),
        )?;

    let analysis = analyze_session(&session, 500);
    Ok(PcapDissectionReport {
        pcap_path: pcap_path.display().to_string(),
        target_vid: vid,
        target_pid: pid,
        resolved_device_addresses: resolved_addrs,
        wire_hid_descriptors,
        control_transfer_summary,
        session,
        analysis,
    })
}

fn extract_control_and_hid_descriptors_via_tshark(
    tshark: &str,
    pcap_path: &Path,
    device_clause: Option<&str>,
) -> Result<(Vec<PcapWireHidDescriptor>, Vec<String>)> {
    let mut clauses = vec!["(usb.transfer_type == 0x02)".to_string()];
    if let Some(dc) = device_clause {
        clauses.push(dc.to_string());
    }
    let filter = clauses.join(" && ");

    let safe_pcap = validate_pcap_input_path(pcap_path)?;
    let output = Command::new(tshark)
        .args([
            "-r",
            &safe_pcap.to_string_lossy(),
            "-Y",
            &filter,
            "-T",
            "fields",
            "-E",
            "separator=\t",
            "-e",
            "frame.number",
            "-e",
            "usb.device_address",
            "-e",
            "usb.bmRequestType",
            "-e",
            "usb.setup.bRequest",
            "-e",
            "usb.setup.wValue",
            "-e",
            "usb.setup.wIndex",
            "-e",
            "usb.data_fragment",
            "-e",
            "usb.capdata",
            "-e",
            "usbhid.data",
            "-e",
            "_ws.col.Info",
        ])
        .output()
        .map_err(|e| SystemCoreError::PlatformError {
            operation: "tshark(control)".to_string(),
            detail: e.to_string(),
        })?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        warn!(
            status = %output.status,
            stderr = %stderr.trim(),
            "tshark control transfer dissection failed; continuing without control summary"
        );
        return Ok((Vec::new(), Vec::new()));
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    Ok(parse_tshark_control_tsv(&stdout))
}

/// Pure parser for USB control transfer TSV lines extracting raw HID Report Descriptors (`0x22`)
/// and summarizing `GET_DESCRIPTOR`, `GET_REPORT`, and `SET_REPORT` transfers.
pub fn parse_tshark_control_tsv(tsv: &str) -> (Vec<PcapWireHidDescriptor>, Vec<String>) {
    let mut wire_descs = Vec::new();
    let mut summary = Vec::new();
    let mut pending_hid_desc: std::collections::BTreeMap<u16, u8> =
        std::collections::BTreeMap::new();

    for line in tsv.lines() {
        if line.trim().is_empty() {
            continue;
        }
        let cols: Vec<&str> = line.split('\t').collect();
        if cols.len() < 10 {
            continue;
        }
        let frame_no: u64 = cols[0].trim().parse().unwrap_or(0);
        let addr: u16 = cols[1].trim().parse().unwrap_or(0);
        let bm_req = cols[2].trim();
        let b_req = cols[3].trim();
        let w_val = cols[4].trim();
        let w_idx = cols[5].trim();
        let data_frag = cols[6].trim();
        let capdata = cols[7].trim();
        let hiddata = cols[8].trim();
        let info = cols[9].trim();

        let payload_str = if !data_frag.is_empty() {
            data_frag
        } else if !hiddata.is_empty() {
            hiddata
        } else {
            capdata
        };

        let is_get_hid_report_req = (b_req == "6" || b_req.eq_ignore_ascii_case("0x06"))
            && (w_val.eq_ignore_ascii_case("0x2200") || w_val == "8704");
        if is_get_hid_report_req {
            let iface = parse_optional_hex_or_dec_u16(w_idx).unwrap_or(0) as u8;
            pending_hid_desc.insert(addr, iface);
            summary.push(format!(
                "Frame #{frame_no} [addr={addr}] GET_DESCRIPTOR(HID Report 0x22) IF={iface}: {info}"
            ));
            continue;
        }

        if (info.contains("GET DESCRIPTOR Response HID Report")
            || (pending_hid_desc.contains_key(&addr) && info.contains("GET DESCRIPTOR Response")))
            && let Ok(bytes) = parse_hex_bytes(payload_str)
            && !bytes.is_empty()
        {
            let iface = pending_hid_desc.remove(&addr).unwrap_or(0);
            let (parsed, parse_error) = match parse_hid_report_descriptor(&bytes) {
                Ok(p) => (Some(p), None),
                Err(e) => (None, Some(e.to_string())),
            };
            wire_descs.push(PcapWireHidDescriptor {
                frame_number: frame_no,
                device_address: addr,
                interface_number: iface,
                byte_length: bytes.len(),
                hex: format_hex(&bytes),
                bytes,
                parsed,
                parse_error,
            });
            summary.push(format!(
                "Frame #{frame_no} [addr={addr}] CAPTURED WIRE HID REPORT DESCRIPTOR IF={iface} ({} bytes)",
                wire_descs.last().map(|d| d.byte_length).unwrap_or(0)
            ));
            continue;
        }

        if info.contains("GET_REPORT")
            || info.contains("SET_REPORT")
            || info.contains("GET DESCRIPTOR")
            || (!bm_req.is_empty() && !b_req.is_empty())
        {
            let data_note = if !payload_str.is_empty() {
                format!(" data=[{payload_str}]")
            } else {
                String::new()
            };
            summary.push(format!("Frame #{frame_no} [addr={addr}] {info}{data_note}"));
        }
    }

    (wire_descs, summary)
}

fn parse_optional_hex_or_dec_u16(raw: &str) -> Option<u16> {
    let trimmed = raw.trim();
    if let Some(hex) = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
    {
        u16::from_str_radix(hex, 16).ok()
    } else {
        trimmed.parse::<u16>().ok()
    }
}

/// Pure parser for `tshark -T fields` TSV lines so pcap extraction logic is unit-testable offline.
pub fn parse_tshark_tsv_output(
    tsv: &str,
    source: &str,
    vid: Option<u16>,
    pid: Option<u16>,
) -> ResearchSession {
    let mut session = ResearchSession::new(
        format!("tshark-import-{}", current_utc_rfc3339()),
        source,
        vid,
        pid,
    );
    let mut seq = 1u64;

    for line in tsv.lines() {
        if line.trim().is_empty() {
            continue;
        }
        let cols: Vec<&str> = line.split('\t').collect();
        if cols.len() < 5 {
            continue;
        }

        let rel_secs: f64 = cols[0].trim().parse().unwrap_or(0.0);
        let elapsed_ms = (rel_secs * 1000.0).max(0.0) as u64;

        let endpoint = parse_optional_hex_u8(cols[1]);
        let direction = match cols[2].trim() {
            "0" => TransferDirection::HostToDevice,
            "1" => TransferDirection::DeviceToHost,
            _ => match endpoint {
                Some(ep) if (ep & 0x80) != 0 => TransferDirection::DeviceToHost,
                Some(_) => TransferDirection::HostToDevice,
                None => TransferDirection::Unknown,
            },
        };
        let interface_number = cols[3].trim().parse::<i32>().ok();

        let capdata = cols[4].trim();
        let hiddata = cols.get(5).map(|s| s.trim()).unwrap_or("");
        let datafrag = cols.get(6).map(|s| s.trim()).unwrap_or("");
        let payload_str = if !hiddata.is_empty() {
            hiddata
        } else if !capdata.is_empty() {
            capdata
        } else {
            datafrag
        };
        let Ok(bytes) = parse_hex_bytes(payload_str) else {
            continue;
        };
        let report_id = bytes.first().copied();

        session.packets.push(make_research_packet(
            seq,
            elapsed_ms,
            direction,
            "usb_pcap",
            interface_number,
            endpoint,
            report_id,
            bytes,
        ));
        seq += 1;
    }

    session
}

/// Runs a strictly read-only, controlled HID probe session across matching interfaces of a VID/PID.
#[allow(clippy::too_many_arguments)]
pub fn run_controlled_probe_for_device(
    discovery: &WindowsHardwareDiscovery,
    vid: u16,
    pid: u16,
    profile_name: &str,
    interface_filter: Option<i32>,
    samples: u32,
    sample_interval_ms: u64,
    cancel: &AtomicBool,
) -> Result<Vec<ControlledProbeReport>> {
    let filter = DeviceFilter {
        vid: Some(vid),
        pid: Some(pid),
        bus_type: Some(BusType::Hid),
        instance_id_contains: None,
    };
    let hid_devices = discovery.discover_filtered(&filter)?;
    if hid_devices.is_empty() {
        return Err(SystemCoreError::DeviceNotFound(format!(
            "No connected HID interfaces found for VID 0x{vid:04X}, PID 0x{pid:04X}"
        )));
    }

    let mut reports = Vec::new();
    for dev in hid_devices {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let Some(path) = dev.device_path.as_deref() else {
            continue;
        };
        let mi = dev.hid.as_ref().and_then(|h| h.interface_number);
        if let Some(target_mi) = interface_filter
            && mi != Some(target_mi)
        {
            continue;
        }

        let mut transport = WindowsHidTransport::open(path, mi)?;
        let native_ids: Vec<ReportIdGroup> = transport
            .report_id_groups()
            .into_iter()
            .map(|(kind, report_ids)| ReportIdGroup { kind, report_ids })
            .collect();

        let report = run_controlled_probe_on_transport(
            &mut transport,
            &native_ids,
            vid,
            pid,
            profile_name,
            samples.clamp(1, 20),
            sample_interval_ms.min(5000),
            cancel,
        );
        reports.push(report);
    }

    if reports.is_empty()
        && let Some(target_mi) = interface_filter
    {
        return Err(SystemCoreError::DeviceNotFound(format!(
            "No connected HID interface MI_{target_mi:02} found for VID 0x{vid:04X}, PID 0x{pid:04X}"
        )));
    }

    Ok(reports)
}

/// Transport-agnostic controlled read-only probe runner (unit-testable via `MockHidTransport`).
#[allow(clippy::too_many_arguments)]
pub fn run_controlled_probe_on_transport(
    transport: &mut dyn HidTransport,
    native_report_ids: &[ReportIdGroup],
    vid: u16,
    pid: u16,
    profile_name: &str,
    samples: u32,
    sample_interval_ms: u64,
    cancel: &AtomicBool,
) -> ControlledProbeReport {
    let iface = transport.interface_info().clone();
    let mut warnings = Vec::new();
    let mut session = ResearchSession::new(
        format!("{profile_name}-mi{:?}", iface.interface_number),
        "controlled_readonly_probe",
        Some(vid),
        Some(pid),
    );
    session.notes.push(
        "Strictly read-only probe profile: zero Output or Feature writes issued.".to_string(),
    );

    let parsed_desc = transport
        .read_descriptor()
        .ok()
        .and_then(|raw| parse_hid_report_descriptor(&raw.bytes).ok());
    let uses_explicit_ids = parsed_desc
        .as_ref()
        .is_some_and(|p| p.uses_explicit_report_ids);

    // Build controlled step list from verified descriptor/HidP metadata (never brute-forcing 0..255).
    let mut steps: Vec<ControlledProbeStep> = Vec::new();
    if let Some(parsed) = &parsed_desc {
        for r in &parsed.input_reports {
            steps.push(ControlledProbeStep {
                name: format!("GetInputReport(0x{:02X})", r.report_id),
                source_reference: "Parsed HID Report Descriptor".to_string(),
                kind: ProbeStepKind::GetInputReport,
                report_id: r.report_id,
                expected_length: r.windows_buffer_length,
                timeout_ms: 250,
                max_retries: 1,
            });
        }
        for r in &parsed.feature_reports {
            steps.push(ControlledProbeStep {
                name: format!("GetFeatureReport(0x{:02X})", r.report_id),
                source_reference: "Parsed HID Report Descriptor".to_string(),
                kind: ProbeStepKind::GetFeatureReport,
                report_id: r.report_id,
                expected_length: r.windows_buffer_length,
                timeout_ms: 250,
                max_retries: 1,
            });
        }
    }

    if steps.is_empty() {
        for g in native_report_ids {
            let (kind, len) = match g.kind {
                HidReportKind::Input => (
                    ProbeStepKind::GetInputReport,
                    usize::from(iface.input_report_byte_length),
                ),
                HidReportKind::Feature => (
                    ProbeStepKind::GetFeatureReport,
                    usize::from(iface.feature_report_byte_length),
                ),
                HidReportKind::Output => continue,
            };
            if len == 0 {
                continue;
            }
            for &id in &g.report_ids {
                steps.push(ControlledProbeStep {
                    name: format!("{kind:?}(0x{id:02X})"),
                    source_reference: "Win32 HidP_GetCaps".to_string(),
                    kind,
                    report_id: id,
                    expected_length: len,
                    timeout_ms: 250,
                    max_retries: 1,
                });
            }
        }
    }

    let start = Instant::now();
    let mut seq = 1u64;

    for sample_idx in 0..samples {
        if cancel.load(Ordering::Relaxed) {
            warnings.push("Probe session cancelled by caller.".to_string());
            break;
        }
        if sample_idx > 0 && sample_interval_ms > 0 {
            let sleep_until = Instant::now() + Duration::from_millis(sample_interval_ms);
            while Instant::now() < sleep_until {
                if cancel.load(Ordering::Relaxed) {
                    warnings.push("Probe session cancelled by caller.".to_string());
                    break;
                }
                let rem = sleep_until.saturating_duration_since(Instant::now());
                thread::sleep(rem.min(Duration::from_millis(50)));
            }
            if cancel.load(Ordering::Relaxed) {
                break;
            }
        }

        for step in &steps {
            if cancel.load(Ordering::Relaxed) {
                break;
            }

            let mut attempt = 0u8;
            loop {
                attempt += 1;
                let res = match step.kind {
                    ProbeStepKind::GetInputReport => {
                        transport.get_input_report(step.report_id, step.expected_length)
                    }
                    ProbeStepKind::GetFeatureReport => {
                        transport.get_feature_report(step.report_id, step.expected_length)
                    }
                    ProbeStepKind::PassiveListenSlice => {
                        match transport
                            .read_input_timeout(Duration::from_millis(step.timeout_ms), cancel)
                        {
                            Ok(Some(b)) => Ok(b),
                            Ok(None) => Err(SystemCoreError::Timeout {
                                timeout_ms: step.timeout_ms,
                                context: step.name.clone(),
                            }),
                            Err(e) => Err(e),
                        }
                    }
                };

                match res {
                    Ok(bytes) => {
                        let rep_kind = match step.kind {
                            ProbeStepKind::GetFeatureReport => HidReportKind::Feature,
                            _ => HidReportKind::Input,
                        };
                        let obs = analyze_windows_report_bytes(
                            &bytes,
                            rep_kind,
                            step.expected_length,
                            uses_explicit_ids,
                        );
                        let hex = format_hex(&bytes);
                        let len = bytes.len();
                        session.packets.push(ResearchPacket {
                            seq,
                            timestamp_utc: current_utc_rfc3339(),
                            elapsed_ms: start.elapsed().as_millis() as u64,
                            direction: TransferDirection::DeviceToHost,
                            bus: "hid_control".to_string(),
                            interface_number: iface.interface_number,
                            endpoint: None,
                            report_id: Some(step.report_id),
                            length: len,
                            hex,
                            bytes,
                            correlation_id: Some(u64::from(sample_idx) + 1),
                            windows_observation: Some(obs),
                            note: Some(format!(
                                "sample={}/{} step={} source={}",
                                sample_idx + 1,
                                samples,
                                step.name,
                                step.source_reference
                            )),
                        });
                        seq += 1;
                        break;
                    }
                    Err(SystemCoreError::Disconnected(msg)) => {
                        warn!(step = %step.name, detail = %msg, "Device disconnected during controlled probe");
                        warnings.push(format!("Disconnected during {}: {msg}", step.name));
                        break;
                    }
                    Err(err) => {
                        if attempt > step.max_retries {
                            warnings.push(format!(
                                "Sample {} {} failed after {} attempt(s): {err}",
                                sample_idx + 1,
                                step.name,
                                attempt
                            ));
                            break;
                        }
                    }
                }
            }
        }
    }

    let analysis = analyze_session(&session, 500);
    info!(
        profile = profile_name,
        packets = session.packets.len(),
        warnings = warnings.len(),
        "Completed controlled read-only probe session"
    );

    ControlledProbeReport {
        profile_name: profile_name.to_string(),
        device_path: transport.device_path().to_string(),
        interface_number: iface.interface_number,
        samples_requested: samples,
        read_only_enforced: true,
        session,
        analysis,
        warnings,
    }
}

fn parse_optional_hex_u8(raw: &str) -> Option<u8> {
    let trimmed = raw.trim();
    let hex = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
        .unwrap_or(trimmed);
    if hex.is_empty() {
        return None;
    }
    u8::from_str_radix(hex, 16).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use system_core::HidInterfaceInfo;
    use system_transport::MockHidTransport;

    #[test]
    fn parses_tshark_tsv_output_into_research_session() {
        let tsv = "0.001000\t0x04\t0\t4\tbc:01:02:03\t\n\
                   0.012500\t0x84\t1\t4\t\tbc010209\n";
        let session = parse_tshark_tsv_output(tsv, "mock.pcapng", Some(0x0600), Some(0x036C));
        assert_eq!(session.packets.len(), 2);
        assert_eq!(
            session.packets[0].direction,
            TransferDirection::HostToDevice
        );
        assert_eq!(session.packets[0].endpoint, Some(0x04));
        assert_eq!(session.packets[0].bytes, vec![0xBC, 0x01, 0x02, 0x03]);
        assert_eq!(
            session.packets[1].direction,
            TransferDirection::DeviceToHost
        );
        assert_eq!(session.packets[1].elapsed_ms, 12);

        let analysis = analyze_session(&session, 100);
        assert_eq!(analysis.correlated_pairs.len(), 1);
        assert_eq!(analysis.correlated_pairs[0].latency_ms, 11);
    }

    #[test]
    fn controlled_readonly_probe_collects_samples_without_writing() {
        let mut mock = MockHidTransport::new(
            "mock://ultima/if4",
            HidInterfaceInfo {
                usage_page: 0x000C,
                usage: 0x0001,
                interface_number: Some(4),
                input_report_byte_length: 32,
                output_report_byte_length: 32,
                feature_report_byte_length: 0,
                ..Default::default()
            },
        );
        mock.set_input_report(0xFD, vec![0xFD, 0x13, 0x7A, 0xEF]);

        let ids = vec![ReportIdGroup {
            kind: HidReportKind::Input,
            report_ids: vec![0x03, 0xFD],
        }];
        let cancel = AtomicBool::new(false);
        let report = run_controlled_probe_on_transport(
            &mut mock,
            &ids,
            0x0600,
            0x036C,
            "readonly-hid-reports",
            2,
            0,
            &cancel,
        );

        assert!(report.read_only_enforced);
        assert!(mock.written_reports().is_empty());
        assert_eq!(report.session.packets.len(), 2);
        assert!(!report.warnings.is_empty()); // 0x03 unconfigured -> warning recorded cleanly
    }

    #[test]
    fn controlled_probe_honors_cancellation_and_ignores_malformed_tshark_rows() {
        let mut mock = MockHidTransport::new(
            "mock://test/cancel-probe",
            HidInterfaceInfo {
                input_report_byte_length: 16,
                ..Default::default()
            },
        );
        mock.set_input_report(0x01, vec![0x01, 0xAA]);
        let ids = vec![ReportIdGroup {
            kind: HidReportKind::Input,
            report_ids: vec![0x01],
        }];
        let cancel = AtomicBool::new(true);
        let report = run_controlled_probe_on_transport(
            &mut mock,
            &ids,
            0x1234,
            0x5678,
            "readonly-hid-reports",
            3,
            1000,
            &cancel,
        );
        assert!(report.session.packets.is_empty());
        assert!(report.warnings.iter().any(|w| w.contains("cancelled")));

        // Malformed / short TSV rows must be skipped without panicking.
        let malformed = "bad\tline\n0.1\t0x81\t1\t0\tnot-hex!!\t\n";
        let session = parse_tshark_tsv_output(malformed, "bad.pcap", None, None);
        assert!(session.packets.is_empty());
    }

    #[test]
    fn extracts_wire_hid_report_descriptor_from_tshark_control_tsv() {
        let tsv = "10\t8\t0x81\t6\t0x2200\t4\t\t\t\tGET DESCRIPTOR Request HID Report\n\
                   11\t8\t\t\t\t\t0602ff0902a1010903150026ff007508954081000904150026ff00750895409100c0\t\t\tGET DESCRIPTOR Response HID Report\n";
        let (descs, summary) = parse_tshark_control_tsv(tsv);
        assert_eq!(descs.len(), 1);
        assert_eq!(descs[0].device_address, 8);
        assert_eq!(descs[0].interface_number, 4);
        assert_eq!(descs[0].byte_length, 34);
        assert!(descs[0].parsed.is_some());
        assert_eq!(summary.len(), 2);
    }
}
