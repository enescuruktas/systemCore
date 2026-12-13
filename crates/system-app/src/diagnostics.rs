use crate::state::ActiveDeviceSession;
use serde::{Deserialize, Serialize};
use system_core::{
    BluetoothRadioState, DeviceCategory, HidReportSignature, InterfaceKind, PhysicalTransport,
    ProtocolEvidenceLevel, current_utc_rfc3339, sha256_hex,
};

pub const SANITIZED_DIAGNOSTIC_SCHEMA: &str = "1.0.0";

/// Strictly allowlisted public diagnostic export.
///
/// Built from scratch using ONLY model-level, non-personal fields:
/// - NEVER includes OS device paths, Windows usernames, machine paths, serial numbers,
///   Bluetooth MAC addresses, container IDs, user-renamed display names, macro payloads,
///   keystroke logs, or raw packet payloads.
pub fn sanitize_public_text(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.contains(r"c:\users\")
        || lower.contains("/users/")
        || lower.contains("/home/")
        || lower.contains("\\\\?\\")
    {
        return None;
    }
    if trimmed
        .split(':')
        .filter(|p| p.len() == 2 && p.chars().all(|c| c.is_ascii_hexdigit()))
        .count()
        >= 5
    {
        return None;
    }
    let clean: String = trimmed
        .chars()
        .filter(|c| !c.is_control())
        .take(128)
        .collect();
    if clean.is_empty() { None } else { Some(clean) }
}

fn is_standard_bluetooth_sig_uuid(uuid: &str) -> bool {
    let lower = uuid.trim().to_ascii_lowercase();
    lower.len() == 36
        && lower.starts_with("0000")
        && lower.ends_with("-0000-1000-8000-00805f9b34fb")
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PublicSanitizedDiagnostic {
    pub schema_version: String,
    pub export_id: String,
    pub exported_at_utc: String,
    pub app_version: String,
    pub os_family: String,
    pub bluetooth_radio_state: BluetoothRadioState,
    pub transport: PhysicalTransport,
    pub category: DeviceCategory,
    pub interfaces: Vec<InterfaceKind>,
    pub vid_pid: Option<String>,
    pub manufacturer: Option<String>,
    pub model: Option<String>,
    pub hardware_revision: Option<String>,
    pub firmware_revision: Option<String>,
    pub hid_signatures: Vec<HidReportSignature>,
    pub gatt_service_uuids: Vec<String>,
    pub gatt_characteristic_uuids: Vec<String>,
    #[serde(default)]
    pub non_standard_gatt_service_count: usize,
    pub match_level: ProtocolEvidenceLevel,
    pub matched_profile_id: Option<String>,
    pub match_reason_codes: Vec<String>,
    #[serde(default)]
    pub hidpp_status: Option<String>,
    #[serde(default)]
    pub hidpp_features: Vec<String>,
    pub missing_evidence: Vec<String>,
    pub capability_summary: Vec<SanitizedCapabilityLine>,
    pub privacy_guarantees: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SanitizedCapabilityLine {
    pub capability: String,
    pub state_kind: String,
    pub verification: String,
    pub reason_code: String,
}

pub fn build_sanitized_diagnostic(
    session: &ActiveDeviceSession,
    radio_state: BluetoothRadioState,
) -> PublicSanitizedDiagnostic {
    let fp = &session.analysis.fingerprint;
    let vid_pid = match (fp.vid, fp.pid) {
        (Some(v), Some(p)) => Some(format!("{v:04X}:{p:04X}")),
        _ => None,
    };

    let now = current_utc_rfc3339();
    let export_id = format!(
        "diag_{}",
        &sha256_hex(format!("{now}|{}|{:?}", session.runtime_id, fp.transport).as_bytes())[..12]
    );

    let match_reason_codes = session
        .analysis
        .match_result
        .candidates
        .first()
        .map(|c| {
            c.reason_codes
                .iter()
                .map(|r| format!("{r:?}"))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    let capability_summary = session
        .capabilities
        .iter()
        .map(|c| SanitizedCapabilityLine {
            capability: c.capability.to_string(),
            state_kind: match &c.state {
                system_core::CapabilityState::Supported { .. } => "supported".to_string(),
                system_core::CapabilityState::Unsupported { .. } => "unsupported".to_string(),
                system_core::CapabilityState::AccessDenied { .. } => "access_denied".to_string(),
                system_core::CapabilityState::Unknown { .. } => "unknown".to_string(),
            },
            verification: format!("{:?}", c.verification).to_ascii_lowercase(),
            reason_code: c.reason_code.clone(),
        })
        .collect();

    let std_gatt_services: Vec<String> = fp
        .gatt_service_uuids
        .iter()
        .filter(|u| is_standard_bluetooth_sig_uuid(u))
        .cloned()
        .collect();
    let non_standard_gatt_service_count = fp
        .gatt_service_uuids
        .len()
        .saturating_sub(std_gatt_services.len());
    let std_gatt_chars: Vec<String> = fp
        .gatt_characteristic_uuids
        .iter()
        .filter(|u| is_standard_bluetooth_sig_uuid(u))
        .cloned()
        .collect();

    PublicSanitizedDiagnostic {
        schema_version: SANITIZED_DIAGNOSTIC_SCHEMA.to_string(),
        export_id,
        exported_at_utc: now,
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        os_family: std::env::consts::OS.to_string(),
        bluetooth_radio_state: radio_state,
        transport: fp.transport,
        category: fp.category,
        interfaces: fp.interfaces.clone(),
        vid_pid,
        manufacturer: fp.manufacturer.as_deref().and_then(sanitize_public_text),
        model: fp.model.as_deref().and_then(sanitize_public_text),
        hardware_revision: fp.hardware_revision.as_deref().and_then(sanitize_public_text),
        firmware_revision: fp.firmware_revision.as_deref().and_then(sanitize_public_text),
        hid_signatures: fp.hid_signatures.clone(),
        gatt_service_uuids: std_gatt_services,
        gatt_characteristic_uuids: std_gatt_chars,
        non_standard_gatt_service_count,
        match_level: session.analysis.match_result.level,
        matched_profile_id: session.analysis.match_result.selected_profile_id.clone(),
match_reason_codes,hidpp_status:session.hidpp_status.as_deref().and_then(sanitize_public_text),
hidpp_features:session.hidpp_snapshot.as_ref().map(|s|s.feature_versions.iter().map(|(id,ver)|format!("{id:04X} v{ver}")).collect()).unwrap_or_default(),
        missing_evidence: session
            .analysis
            .missing_evidence
            .iter()
            .filter_map(|m| sanitize_public_text(m))
            .collect(),
        capability_summary,
        privacy_guarantees: vec![
            "Built strictly from allowlisted model-level metadata and standard Bluetooth SIG UUIDs.".to_string(),
            "Contains zero MAC addresses, serial numbers, OS paths, container IDs, keystrokes, or raw packets.".to_string(),
        ],
    }
}
