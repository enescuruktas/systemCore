use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use system_core::telemetry::current_utc_rfc3339;
use system_core::{
    BusType, DescriptorSource, DeviceFilter, DeviceIdentity, HardwareDiscoveryProvider,
    HidInterfaceInfo, HidReportKind, HidTransport, Result, SystemCoreError,
};
use system_discovery::WindowsHardwareDiscovery;
use system_protocol::{
    ParsedHidDescriptor, WindowsBufferObservation, analyze_windows_report_bytes, format_hex,
    parse_hid_report_descriptor,
};
use system_transport::{
    WindowsHidTransport, inspect_hid_interface_metadata, read_hidapi_reconstructed_descriptor,
};
use tracing::{debug, info, warn};

/// Report IDs discovered natively from Windows `HidP_GetButtonCaps`/`HidP_GetValueCaps`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportIdGroup {
    pub kind: HidReportKind,
    pub report_ids: Vec<u8>,
}

/// Complete descriptor inspection report for a single HID interface.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HidDescriptorReport {
    pub instance_id: String,
    pub device_path: String,
    pub vid: Option<u16>,
    pub pid: Option<u16>,
    pub product: Option<String>,
    pub interface_number: Option<i32>,
    pub win32_caps: HidInterfaceInfo,
    pub win32_discovered_report_ids: Vec<ReportIdGroup>,
    pub descriptor_source: DescriptorSource,
    pub descriptor_source_note: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub raw_descriptor_hex: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub raw_descriptor_bytes: Option<Vec<u8>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parsed_descriptor: Option<ParsedHidDescriptor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Timestamped raw HID packet captured during monitoring or read-only probing.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PacketRecord {
    pub timestamp_utc: String,
    pub elapsed_ms: u64,
    pub source_method: String,
    pub kind: HidReportKind,
    pub report_id: u8,
    pub length: usize,
    pub hex: String,
    pub bytes: Vec<u8>,
    pub windows_observation: WindowsBufferObservation,
}

/// Outcome of a single read-only `GetInputReport` or `GetFeatureReport` probe.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReportProbeOutcome {
    pub kind: HidReportKind,
    pub report_id: u8,
    pub requested_length: usize,
    pub success: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub packet: Option<PacketRecord>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Configuration for a passive HID monitoring / read-only probing session.
#[derive(Debug, Clone)]
pub struct MonitorOptions {
    pub duration: Duration,
    pub read_timeout: Duration,
    pub probe_input_reports: bool,
    pub probe_feature_reports: bool,
    pub max_packets: usize,
}

impl Default for MonitorOptions {
    fn default() -> Self {
        Self {
            duration: Duration::from_secs(10),
            read_timeout: Duration::from_millis(250),
            probe_input_reports: true,
            probe_feature_reports: true,
            max_packets: 1000,
        }
    }
}

/// Complete report of a HID monitoring and read-only probe session on one interface.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MonitorReport {
    pub device_path: String,
    pub usage_page: u16,
    pub usage: u16,
    pub interface_number: Option<i32>,
    pub started_at_utc: String,
    pub finished_at_utc: String,
    pub duration_ms: u64,
    pub stopped_reason: String,
    pub packets: Vec<PacketRecord>,
    pub probes: Vec<ReportProbeOutcome>,
    pub warnings: Vec<String>,
}

/// Full structured diagnostic export bundle for a target hardware VID/PID.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiagnosticExport {
    pub schema_version: String,
    pub exported_at_utc: String,
    pub host_os: String,
    pub target_vid: Option<u16>,
    pub target_pid: Option<u16>,
    pub telemetry_policy: String,
    pub matched_devices: Vec<DeviceIdentity>,
    pub profile_notes: Vec<String>,
    pub hid_descriptors: Vec<HidDescriptorReport>,
    pub monitor_sessions: Vec<MonitorReport>,
}

/// Inspects HID report descriptors and Win32 preparsed capabilities for all matching HID interfaces.
pub fn inspect_hid_descriptors(
    discovery: &WindowsHardwareDiscovery,
    vid: Option<u16>,
    pid: Option<u16>,
) -> Result<Vec<HidDescriptorReport>> {
    let filter = DeviceFilter {
        vid,
        pid,
        bus_type: Some(BusType::Hid),
        instance_id_contains: None,
    };
    let hid_devices = discovery.discover_filtered(&filter)?;
    let mut reports = Vec::with_capacity(hid_devices.len());

    for dev in hid_devices {
        let Some(path) = dev.device_path.clone() else {
            continue;
        };
        let mi = dev.hid.as_ref().and_then(|h| h.interface_number);

        let (win32_caps, win32_report_ids) = match inspect_hid_interface_metadata(&path, mi) {
            Ok(meta) => (
                meta.interface_info,
                meta.report_id_groups
                    .into_iter()
                    .map(|(kind, report_ids)| ReportIdGroup { kind, report_ids })
                    .collect(),
            ),
            Err(_) => (dev.hid.clone().unwrap_or_default(), Vec::new()),
        };

        match read_hidapi_reconstructed_descriptor(&path) {
            Ok(raw_desc) => {
                let raw_hex = format_hex(&raw_desc.bytes);
                let (parsed, parse_err) = match parse_hid_report_descriptor(&raw_desc.bytes) {
                    Ok(p) => (Some(p), None),
                    Err(e) => (None, Some(e.to_string())),
                };

                reports.push(HidDescriptorReport {
                    instance_id: dev.instance_id,
                    device_path: path,
                    vid: dev.vid,
                    pid: dev.pid,
                    product: dev.product,
                    interface_number: mi,
                    win32_caps,
                    win32_discovered_report_ids: win32_report_ids,
                    descriptor_source: raw_desc.source,
                    descriptor_source_note: raw_desc.note,
                    raw_descriptor_hex: Some(raw_hex),
                    raw_descriptor_bytes: Some(raw_desc.bytes),
                    parsed_descriptor: parsed,
                    error: parse_err,
                });
            }
            Err(err) => {
                let fallback_source = win32_caps
                    .descriptor_source
                    .unwrap_or(DescriptorSource::Unavailable);
                reports.push(HidDescriptorReport {
                    instance_id: dev.instance_id,
                    device_path: path,
                    vid: dev.vid,
                    pid: dev.pid,
                    product: dev.product,
                    interface_number: mi,
                    win32_caps,
                    win32_discovered_report_ids: win32_report_ids,
                    descriptor_source: fallback_source,
                    descriptor_source_note:
                        "HIDAPI reconstructed descriptor unavailable; showing Win32 HidP_GetCaps summary only."
                            .to_string(),
                    raw_descriptor_hex: None,
                    raw_descriptor_bytes: None,
                    parsed_descriptor: None,
                    error: Some(err.to_string()),
                });
            }
        }
    }

    Ok(reports)
}

/// Runs passive HID monitoring and optional read-only `GetInputReport`/`GetFeatureReport` probes
/// on every matching HID interface for the given VID/PID.
pub fn monitor_hid_device(
    discovery: &WindowsHardwareDiscovery,
    vid: u16,
    pid: u16,
    options: &MonitorOptions,
    cancel: &AtomicBool,
) -> Result<Vec<MonitorReport>> {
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

    let mut sessions = Vec::with_capacity(hid_devices.len());
    for dev in hid_devices {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let Some(path) = dev.device_path.as_deref() else {
            continue;
        };
        let mi = dev.hid.as_ref().and_then(|h| h.interface_number);

        match WindowsHidTransport::open(path, mi) {
            Ok(mut transport) => {
                let native_ids: Vec<ReportIdGroup> = transport
                    .report_id_groups()
                    .into_iter()
                    .map(|(kind, report_ids)| ReportIdGroup { kind, report_ids })
                    .collect();
                let report = monitor_transport(&mut transport, &native_ids, options, cancel);
                sessions.push(report);
            }
            Err(err) => {
                let now = current_utc_rfc3339();
                let iface = dev.hid.unwrap_or_default();
                sessions.push(MonitorReport {
                    device_path: path.to_string(),
                    usage_page: iface.usage_page,
                    usage: iface.usage,
                    interface_number: mi,
                    started_at_utc: now.clone(),
                    finished_at_utc: now,
                    duration_ms: 0,
                    stopped_reason: format!("open_failed: {err}"),
                    packets: Vec::new(),
                    probes: Vec::new(),
                    warnings: vec![format!("Could not open HID interface: {err}")],
                });
            }
        }
    }

    Ok(sessions)
}

/// Core transport-agnostic HID monitoring & read-only probing engine.
///
/// Works identically against `WindowsHidTransport` and `MockHidTransport`.
pub fn monitor_transport(
    transport: &mut dyn HidTransport,
    known_report_ids: &[ReportIdGroup],
    options: &MonitorOptions,
    cancel: &AtomicBool,
) -> MonitorReport {
    let started_at_utc = current_utc_rfc3339();
    let start = Instant::now();
    let iface = transport.interface_info().clone();
    let mut warnings = Vec::new();
    let mut probes = Vec::new();
    let mut packets = Vec::new();

    // Parse descriptor if available to determine exact per-report lengths and explicit Report ID usage.
    let parsed_descriptor = match transport.read_descriptor() {
        Ok(raw) => match parse_hid_report_descriptor(&raw.bytes) {
            Ok(parsed) => Some(parsed),
            Err(err) => {
                warnings.push(format!("Descriptor parse warning: {err}"));
                None
            }
        },
        Err(err) => {
            debug!(path = transport.device_path(), error = %err, "Descriptor unavailable before monitor");
            None
        }
    };

    let uses_explicit_ids = parsed_descriptor
        .as_ref()
        .is_some_and(|p| p.uses_explicit_report_ids);

    // 1. Optional read-only GetInputReport probes
    if options.probe_input_reports && iface.input_report_byte_length > 0 {
        let mut input_targets: BTreeSet<(u8, usize)> = BTreeSet::new();
        if let Some(parsed) = &parsed_descriptor {
            for r in &parsed.input_reports {
                input_targets.insert((r.report_id, r.windows_buffer_length));
            }
        }
        for group in known_report_ids
            .iter()
            .filter(|g| g.kind == HidReportKind::Input)
        {
            for &id in &group.report_ids {
                if !input_targets.iter().any(|(eid, _)| *eid == id) {
                    input_targets.insert((id, usize::from(iface.input_report_byte_length)));
                }
            }
        }
        if input_targets.is_empty() {
            input_targets.insert((0, usize::from(iface.input_report_byte_length)));
        }

        for (report_id, req_len) in input_targets {
            if cancel.load(Ordering::Relaxed) {
                break;
            }
            match transport.get_input_report(report_id, req_len) {
                Ok(bytes) => {
                    let obs = analyze_windows_report_bytes(
                        &bytes,
                        HidReportKind::Input,
                        req_len,
                        uses_explicit_ids,
                    );
                    let pkt = PacketRecord {
                        timestamp_utc: current_utc_rfc3339(),
                        elapsed_ms: start.elapsed().as_millis() as u64,
                        source_method: "get_input_report".to_string(),
                        kind: HidReportKind::Input,
                        report_id: bytes.first().copied().unwrap_or(report_id),
                        length: bytes.len(),
                        hex: format_hex(&bytes),
                        bytes,
                        windows_observation: obs,
                    };
                    probes.push(ReportProbeOutcome {
                        kind: HidReportKind::Input,
                        report_id,
                        requested_length: req_len,
                        success: true,
                        packet: Some(pkt),
                        error: None,
                    });
                }
                Err(err) => {
                    probes.push(ReportProbeOutcome {
                        kind: HidReportKind::Input,
                        report_id,
                        requested_length: req_len,
                        success: false,
                        packet: None,
                        error: Some(err.to_string()),
                    });
                }
            }
        }
    }

    // 2. Optional read-only GetFeatureReport probes
    if options.probe_feature_reports && iface.feature_report_byte_length > 0 {
        let mut feature_targets: BTreeSet<(u8, usize)> = BTreeSet::new();
        if let Some(parsed) = &parsed_descriptor {
            for r in &parsed.feature_reports {
                feature_targets.insert((r.report_id, r.windows_buffer_length));
            }
        }
        for group in known_report_ids
            .iter()
            .filter(|g| g.kind == HidReportKind::Feature)
        {
            for &id in &group.report_ids {
                if !feature_targets.iter().any(|(eid, _)| *eid == id) {
                    feature_targets.insert((id, usize::from(iface.feature_report_byte_length)));
                }
            }
        }
        if feature_targets.is_empty() {
            feature_targets.insert((0, usize::from(iface.feature_report_byte_length)));
        }

        for (report_id, req_len) in feature_targets {
            if cancel.load(Ordering::Relaxed) {
                break;
            }
            match transport.get_feature_report(report_id, req_len) {
                Ok(bytes) => {
                    let obs = analyze_windows_report_bytes(
                        &bytes,
                        HidReportKind::Feature,
                        req_len,
                        uses_explicit_ids,
                    );
                    let pkt = PacketRecord {
                        timestamp_utc: current_utc_rfc3339(),
                        elapsed_ms: start.elapsed().as_millis() as u64,
                        source_method: "get_feature_report".to_string(),
                        kind: HidReportKind::Feature,
                        report_id: bytes.first().copied().unwrap_or(report_id),
                        length: bytes.len(),
                        hex: format_hex(&bytes),
                        bytes,
                        windows_observation: obs,
                    };
                    probes.push(ReportProbeOutcome {
                        kind: HidReportKind::Feature,
                        report_id,
                        requested_length: req_len,
                        success: true,
                        packet: Some(pkt),
                        error: None,
                    });
                }
                Err(err) => {
                    probes.push(ReportProbeOutcome {
                        kind: HidReportKind::Feature,
                        report_id,
                        requested_length: req_len,
                        success: false,
                        packet: None,
                        error: Some(err.to_string()),
                    });
                }
            }
        }
    }

    // 3. Passive listening loop
    let mut stopped_reason = "completed".to_string();
    let listen_deadline = Instant::now() + options.duration;

    if options.duration.is_zero() {
        stopped_reason = "probe_only".to_string();
    } else if iface.input_report_byte_length == 0 {
        stopped_reason = "no_input_reports".to_string();
        warnings.push("Interface declares InputReportByteLength=0; skipped passive listen.".into());
    } else {
        while Instant::now() < listen_deadline && packets.len() < options.max_packets {
            if cancel.load(Ordering::Relaxed) {
                stopped_reason = "cancelled".to_string();
                break;
            }

            let remaining = listen_deadline.saturating_duration_since(Instant::now());
            let step_timeout = remaining.min(options.read_timeout);
            if step_timeout.is_zero() {
                break;
            }

            match transport.read_input_timeout(step_timeout, cancel) {
                Ok(Some(bytes)) => {
                    let report_id = bytes.first().copied().unwrap_or(0);
                    let obs = analyze_windows_report_bytes(
                        &bytes,
                        HidReportKind::Input,
                        usize::from(iface.input_report_byte_length),
                        uses_explicit_ids,
                    );
                    packets.push(PacketRecord {
                        timestamp_utc: current_utc_rfc3339(),
                        elapsed_ms: start.elapsed().as_millis() as u64,
                        source_method: "passive_read".to_string(),
                        kind: HidReportKind::Input,
                        report_id,
                        length: bytes.len(),
                        hex: format_hex(&bytes),
                        bytes,
                        windows_observation: obs,
                    });
                }
                Ok(None) => {
                    // Clean timeout slice — continue listening until deadline.
                }
                Err(SystemCoreError::Cancelled(_)) => {
                    stopped_reason = "cancelled".to_string();
                    break;
                }
                Err(SystemCoreError::Disconnected(msg)) => {
                    warn!(path = transport.device_path(), detail = %msg, "HID device disconnected");
                    stopped_reason = "disconnected".to_string();
                    warnings.push(format!("Device disconnected during monitor: {msg}"));
                    break;
                }
                Err(SystemCoreError::AccessDenied(msg)) => {
                    stopped_reason = "access_denied".to_string();
                    warnings.push(format!("Passive read access denied: {msg}"));
                    break;
                }
                Err(err) => {
                    stopped_reason = "error".to_string();
                    warnings.push(format!("Passive read error: {err}"));
                    break;
                }
            }
        }
    }

    info!(
        path = transport.device_path(),
        packets = packets.len(),
        probes = probes.len(),
        stopped_reason = %stopped_reason,
        "Finished HID monitor session"
    );

    MonitorReport {
        device_path: transport.device_path().to_string(),
        usage_page: iface.usage_page,
        usage: iface.usage,
        interface_number: iface.interface_number,
        started_at_utc,
        finished_at_utc: current_utc_rfc3339(),
        duration_ms: start.elapsed().as_millis() as u64,
        stopped_reason,
        packets,
        probes,
        warnings,
    }
}

/// Generates a full structured diagnostic export for a target VID/PID (or all devices if omitted).
pub fn export_device_diagnostics(
    discovery: &WindowsHardwareDiscovery,
    vid: Option<u16>,
    pid: Option<u16>,
    listen_seconds: u64,
    cancel: &AtomicBool,
) -> Result<DiagnosticExport> {
    let filter = DeviceFilter {
        vid,
        pid,
        bus_type: None,
        instance_id_contains: None,
    };

    let matched_devices = discovery.discover_filtered(&filter)?;
    let mut profile_notes = Vec::new();
    for dev in &matched_devices {
        for note in discovery.registry().diagnostic_notes(dev) {
            if !profile_notes.contains(&note) {
                profile_notes.push(note);
            }
        }
    }

    let hid_descriptors = inspect_hid_descriptors(discovery, vid, pid)?;

    let monitor_sessions = match (vid, pid) {
        (Some(v), Some(p)) if !hid_descriptors.is_empty() => {
            let opts = MonitorOptions {
                duration: Duration::from_secs(listen_seconds),
                ..Default::default()
            };
            match monitor_hid_device(discovery, v, p, &opts, cancel) {
                Ok(sessions) => sessions,
                Err(err) => {
                    warn!(vid = v, pid = p, error = %err, "HID monitoring failed during diagnostic export");
                    Vec::new()
                }
            }
        }
        _ => Vec::new(),
    };

    Ok(DiagnosticExport {
        schema_version: "1.0.0".to_string(),
        exported_at_utc: current_utc_rfc3339(),
        host_os: format!("{} ({})", std::env::consts::OS, std::env::consts::ARCH),
        target_vid: vid,
        target_pid: pid,
        telemetry_policy: "Strictly evidence-based: unavailable hardware metrics remain null with DataProvenance::Unavailable. Reconstructed Windows HIDAPI descriptors are explicitly distinguished from raw USB descriptors."
            .to_string(),
        matched_devices,
        profile_notes,
        hid_descriptors,
        monitor_sessions,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use system_core::DescriptorSource;
    use system_transport::{MockHidTransport, MockReadEvent};

    #[test]
    fn monitor_transport_captures_probes_passive_packets_and_disconnect() {
        let mut mock = MockHidTransport::new(
            "mock://test/hid",
            HidInterfaceInfo {
                usage_page: 0x000C,
                usage: 0x0001,
                interface_number: Some(4),
                input_report_byte_length: 16,
                output_report_byte_length: 16,
                feature_report_byte_length: 0,
                ..Default::default()
            },
        );
        mock.set_descriptor(
            vec![
                0x05, 0x0C, 0x09, 0x01, 0xA1, 0x01, 0x85, 0xBC, 0x75, 0x08, 0x95, 0x0F, 0x81, 0x02,
                0xC0,
            ],
            DescriptorSource::WindowsHidApiReconstructed,
            "Mock descriptor",
        );

        let mut probe_resp = vec![0u8; 16];
        probe_resp[0] = 0xBC;
        mock.set_input_report(0xBC, probe_resp);

        let mut live_pkt = vec![0u8; 16];
        live_pkt[0] = 0xBC;
        live_pkt[1] = 0x7A;
        mock.push_read_event(MockReadEvent::Data(live_pkt));
        mock.push_read_event(MockReadEvent::Disconnected("Dongle removed".into()));

        let opts = MonitorOptions {
            duration: Duration::from_secs(2),
            read_timeout: Duration::from_millis(50),
            probe_input_reports: true,
            probe_feature_reports: false,
            max_packets: 10,
        };
        let cancel = AtomicBool::new(false);

        let report = monitor_transport(&mut mock, &[], &opts, &cancel);
        assert_eq!(report.probes.len(), 1);
        assert!(report.probes[0].success);
        assert!(
            report.probes[0]
                .packet
                .as_ref()
                .unwrap()
                .windows_observation
                .payload_all_zero
        );
        assert_eq!(report.packets.len(), 1);
        assert_eq!(report.packets[0].report_id, 0xBC);
        assert!(!report.packets[0].windows_observation.payload_all_zero);
        assert_eq!(report.stopped_reason, "disconnected");

        // Ensure JSON export serializes cleanly
        let json = serde_json::to_string_pretty(&report).unwrap();
        assert!(json.contains("\"stopped_reason\": \"disconnected\""));
    }

    #[test]
    fn monitor_transport_respects_cancellation_immediately() {
        let mut mock = MockHidTransport::new(
            "mock://test/cancel",
            HidInterfaceInfo {
                input_report_byte_length: 65,
                ..Default::default()
            },
        );
        let cancel = AtomicBool::new(true);
        let opts = MonitorOptions {
            duration: Duration::from_secs(5),
            read_timeout: Duration::from_millis(50),
            probe_input_reports: false,
            probe_feature_reports: false,
            max_packets: 10,
        };

        let report = monitor_transport(&mut mock, &[], &opts, &cancel);
        assert_eq!(report.stopped_reason, "cancelled");
        assert!(report.packets.is_empty());
    }
}
