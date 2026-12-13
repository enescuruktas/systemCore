use crate::profile_schema::{ProtocolProfile, parse_and_validate_profile_json};
use system_core::{
    DeviceFingerprint, MatchReasonCode, ProtocolEvidenceLevel, ProtocolMatchCandidate,
    ProtocolMatchResult, Result, normalize_bluetooth_uuid,
};

const BUILTIN_PROFILES_JSON: &[&str] = &[
    include_str!("../../../profiles/builtin/aula_f87_pro_wired.json"),
    include_str!("../../../profiles/builtin/aula_f87_pro_rf24.json"),
    include_str!("../../../profiles/builtin/generic_ble_keyboard_bas.json"),
    include_str!("../../../profiles/builtin/generic_bt_classic_keyboard.json"),
    include_str!("../../../profiles/builtin/gamepower_ultima_modes.json"),
    include_str!("../../../profiles/builtin/logitech_k380s_ble.json"),
    include_str!("../../../profiles/builtin/logitech_hidpp20_bolt_receiver.json"),
    include_str!("../../../profiles/builtin/logitech_hidpp20_mouse_usb.json"),
];

/// Deterministic offline protocol catalog.
///
/// Builtin profiles are embedded and trusted at compile time; unsigned local profiles
/// may be added for presentation, layout, and standard read-only operations.
pub struct ProtocolCatalog {
    profiles: Vec<ProtocolProfile>,
}

impl Default for ProtocolCatalog {
    fn default() -> Self {
        Self::with_builtin_profiles()
    }
}

impl ProtocolCatalog {
    pub fn empty() -> Self {
        Self {
            profiles: Vec::new(),
        }
    }

    pub fn with_builtin_profiles() -> Self {
        let mut catalog = Self::empty();
        for raw in BUILTIN_PROFILES_JSON {
            if let Ok(profile) = parse_and_validate_profile_json(raw, true) {
                catalog.profiles.push(profile);
            }
        }
        catalog
    }

    pub fn profiles(&self) -> &[ProtocolProfile] {
        &self.profiles
    }

    pub fn find_by_id(&self, profile_id: &str) -> Option<&ProtocolProfile> {
        self.profiles.iter().find(|p| p.profile_id == profile_id)
    }

    /// Registers a validated unsigned local profile (replaces existing non-builtin with same ID).
    pub fn register_local_profile(&mut self, profile: ProtocolProfile) -> Result<()> {
        crate::profile_schema::validate_profile(&profile, false)?;
        if let Some(existing) = self
            .profiles
            .iter()
            .find(|p| p.profile_id == profile.profile_id && p.trusted_builtin)
        {
            return Err(system_core::SystemCoreError::AccessDenied(format!(
                "Cannot override trusted builtin profile '{}'",
                existing.profile_id
            )));
        }
        self.profiles.retain(|p| p.profile_id != profile.profile_id);
        self.profiles.push(profile);
        Ok(())
    }

    /// Removes an unsigned local profile (never removes trusted builtin profiles).
    pub fn remove_local_profile(&mut self, profile_id: &str) -> bool {
        let before = self.profiles.len();
        self.profiles
            .retain(|p| p.trusted_builtin || p.profile_id != profile_id);
        self.profiles.len() != before
    }
    ///
    /// Rules:
    /// - Wrong transport is rejected immediately (`WrongTransport`).
    /// - Missing required hardware/GATT/HID fields prevent a `Matched` verdict (`Unknown` values are NEVER wildcards).
    /// - Name hints alone produce at most `Candidate`, never `Matched`.
    /// - Ambiguous ties across distinct vendor/protocol profiles reject automatic selection.
    pub fn match_fingerprint(&self, fp: &DeviceFingerprint) -> ProtocolMatchResult {
        let mut candidates = Vec::new();

        for profile in &self.profiles {
            let eval = evaluate_single_profile(profile, fp);
            candidates.push(eval);
        }

        candidates.sort_by(|a, b| {
            let a_trusted = self
                .find_by_id(&a.profile_id)
                .is_some_and(|p| p.trusted_builtin);
            let b_trusted = self
                .find_by_id(&b.profile_id)
                .is_some_and(|p| p.trusted_builtin);
            b.level
                .cmp(&a.level)
                .then_with(|| b_trusted.cmp(&a_trusted))
                .then_with(|| b.score.cmp(&a.score))
                .then_with(|| a.profile_id.cmp(&b.profile_id))
        });

        let matched: Vec<&ProtocolMatchCandidate> = candidates
            .iter()
            .filter(|c| c.level == ProtocolEvidenceLevel::Matched)
            .collect();

        if matched.len() > 1 {
            let top_score = matched[0].score;
            let tied: Vec<&ProtocolMatchCandidate> = matched
                .iter()
                .copied()
                .filter(|c| c.score == top_score)
                .collect();
            let distinct_adapters = tied
                .iter()
                .map(|c| c.adapter_id.as_str())
                .collect::<std::collections::BTreeSet<_>>();
            if tied.len() > 1 && distinct_adapters.len() > 1 {
                for c in &mut candidates {
                    if c.level == ProtocolEvidenceLevel::Matched && c.score == top_score {
                        c.level = ProtocolEvidenceLevel::Candidate;
                        c.reason_codes.push(MatchReasonCode::AmbiguousTie);
                    }
                }
                return ProtocolMatchResult {
                    level: ProtocolEvidenceLevel::Candidate,
                    selected_profile_id: None,
                    selected_adapter_id: None,
                    ambiguous: true,
                    candidates,
                    summary: "Ambiguous protocol tie across conflicting profiles; automatic protocol selection rejected.".to_string(),
                };
            }
        }

        if let Some(best) = matched.first() {
            let selected_profile_id = best.profile_id.clone();
            let selected_adapter_id = best.adapter_id.clone();
            let summary = format!(
                "Matched '{}' ({}) via deterministic hardware/protocol evidence.",
                best.display_name, best.profile_id
            );
            return ProtocolMatchResult {
                level: ProtocolEvidenceLevel::Matched,
                selected_profile_id: Some(selected_profile_id),
                selected_adapter_id: Some(selected_adapter_id),
                ambiguous: false,
                candidates,
                summary,
            };
        }

        let has_candidate = candidates
            .iter()
            .any(|c| c.level == ProtocolEvidenceLevel::Candidate);
        ProtocolMatchResult {
            level: if has_candidate {
                ProtocolEvidenceLevel::Candidate
            } else {
                ProtocolEvidenceLevel::Unknown
            },
            selected_profile_id: None,
            selected_adapter_id: None,
            ambiguous: false,
            candidates,
            summary: if has_candidate {
                "Candidate profile hints found, but required protocol evidence is incomplete."
                    .to_string()
            } else {
                "No known protocol signature matched; operating in safe read-only fallback mode."
                    .to_string()
            },
        }
    }
}

fn evaluate_single_profile(
    profile: &ProtocolProfile,
    fp: &DeviceFingerprint,
) -> ProtocolMatchCandidate {
    let mut matched_evidence = Vec::new();
    let mut missing_evidence = Vec::new();
    let mut reason_codes = Vec::new();
    let mut score = 0u32;

    if fp.transport != profile.transport {
        reason_codes.push(MatchReasonCode::WrongTransport);
        missing_evidence.push(format!(
            "Expected transport {}, observed {}",
            profile.transport, fp.transport
        ));
        return ProtocolMatchCandidate {
            profile_id: profile.profile_id.clone(),
            display_name: profile.display_name.clone(),
            adapter_id: profile.adapter_id.clone(),
            level: ProtocolEvidenceLevel::Unknown,
            score: 0,
            matched_evidence,
            missing_evidence,
            reason_codes,
        };
    }
    reason_codes.push(MatchReasonCode::TransportMatched);
    matched_evidence.push(format!("Transport matched: {}", fp.transport));
    score += 10;

    for ex in &profile.exclusions {
        let vid_hit = ex.vid.is_none_or(|v| fp.vid == Some(v));
        let pid_hit = ex.pid.is_none_or(|p| fp.pid == Some(p));
        let tr_hit = ex.transport.is_none_or(|t| fp.transport == t);
        if (ex.vid.is_some() || ex.pid.is_some()) && vid_hit && pid_hit && tr_hit {
            reason_codes.push(MatchReasonCode::ExclusionMatched);
            missing_evidence.push(format!("Excluded: {}", ex.reason));
            return ProtocolMatchCandidate {
                profile_id: profile.profile_id.clone(),
                display_name: profile.display_name.clone(),
                adapter_id: profile.adapter_id.clone(),
                level: ProtocolEvidenceLevel::Unknown,
                score: 0,
                matched_evidence,
                missing_evidence,
                reason_codes,
            };
        }
    }

    let mut hard_mismatch = false;

    for req_iface in &profile.required_interfaces {
        if fp.interfaces.contains(req_iface) {
            reason_codes.push(MatchReasonCode::InterfaceMatched);
            matched_evidence.push(format!("Interface present: {req_iface}"));
            score += 10;
        } else {
            hard_mismatch = true;
            missing_evidence.push(format!("Missing required interface: {req_iface}"));
        }
    }

    if profile.match_rules.require_keyboard_category
        && fp.category != system_core::DeviceCategory::Keyboard
    {
        hard_mismatch = true;
        missing_evidence.push("Device category is not confirmed as Keyboard".to_string());
    }

    if let (Some(req_vid), Some(req_pid)) = (profile.match_rules.vid, profile.match_rules.pid) {
        if fp.vid == Some(req_vid) && fp.pid == Some(req_pid) {
            reason_codes.push(MatchReasonCode::VidPidMatched);
            matched_evidence.push(format!("VID:PID matched: {req_vid:04X}:{req_pid:04X}"));
            score += 30;
        } else {
            hard_mismatch = true;
            missing_evidence.push(format!(
                "Missing required VID:PID {req_vid:04X}:{req_pid:04X}"
            ));
        }
    } else if let Some(req_vid) = profile.match_rules.vid {
        if fp.vid == Some(req_vid) {
            matched_evidence.push(format!("Vendor ID matched: {req_vid:04X}"));
            score += 20;
        } else {
            hard_mismatch = true;
            missing_evidence.push(format!("Missing required Vendor ID {req_vid:04X}"));
        }
    } else if profile.match_rules.pid.is_some() {
        hard_mismatch = true;
        missing_evidence.push("Incomplete VID:PID rule (PID without VID)".to_string());
    }

    if let Some(req_hw) = profile.match_rules.required_hardware_revision.as_deref() {
        if fp.hardware_revision.as_deref() == Some(req_hw) {
            matched_evidence.push(format!("Hardware revision matched: {req_hw}"));
            score += 10;
        } else {
            hard_mismatch = true;
            missing_evidence.push(format!("Missing required hardware revision {req_hw}"));
        }
    }

    if profile.match_rules.required_hid_usage_page.is_some()
        || profile.match_rules.required_hid_usage.is_some()
        || profile.match_rules.required_hid_feature_len.is_some()
        || profile.match_rules.required_hid_input_len.is_some()
        || profile.match_rules.required_hid_output_len.is_some()
        || !profile.match_rules.required_hid_report_ids.is_empty()
    {
        // All HID constraints MUST be satisfied by the SAME physical HID endpoint signature.
        let hid_hit = fp.hid_signatures.iter().any(|sig| {
            profile
                .match_rules
                .required_hid_usage_page
                .is_none_or(|up| sig.usage_page == up)
                && profile
                    .match_rules
                    .required_hid_usage
                    .is_none_or(|u| sig.usage == u)
                && profile
                    .match_rules
                    .required_hid_feature_len
                    .is_none_or(|fl| sig.feature_len == fl)
                && profile
                    .match_rules
                    .required_hid_input_len
                    .is_none_or(|il| sig.input_len == il)
                && profile
                    .match_rules
                    .required_hid_output_len
                    .is_none_or(|ol| sig.output_len == ol)
                && profile
                    .match_rules
                    .required_hid_report_ids
                    .iter()
                    .all(|rid| sig.report_ids.contains(rid))
        });
        if hid_hit {
            reason_codes.push(MatchReasonCode::HidSignatureMatched);
            matched_evidence.push("HID usage/report signature matched".to_string());
            score += 35;
        } else {
            hard_mismatch = true;
            missing_evidence.push("Missing required HID usage/report signature".to_string());
        }
    }

    if !profile.match_rules.required_gatt_services.is_empty() {
        let normalized_fp_svcs: Vec<String> = fp
            .gatt_service_uuids
            .iter()
            .map(|u| normalize_bluetooth_uuid(u))
            .collect();
        let all_present = profile
            .match_rules
            .required_gatt_services
            .iter()
            .all(|req| normalized_fp_svcs.contains(&normalize_bluetooth_uuid(req)));
        if all_present {
            reason_codes.push(MatchReasonCode::GattSignatureMatched);
            matched_evidence.push("Required GATT service UUIDs matched".to_string());
            score += 25;
        } else {
            hard_mismatch = true;
            missing_evidence.push("Missing required GATT service UUID(s)".to_string());
        }
    }

    for opt in &profile.match_rules.optional_gatt_services {
        let norm = normalize_bluetooth_uuid(opt);
        if fp
            .gatt_service_uuids
            .iter()
            .any(|u| normalize_bluetooth_uuid(u) == norm)
        {
            matched_evidence.push(format!("Optional GATT service present: {norm}"));
            score += 5;
        }
    }

    let name_hint_hit = fp.name_hint.as_deref().is_some_and(|hint| {
        let lower = hint.to_ascii_lowercase();
        profile
            .match_rules
            .name_hints
            .iter()
            .any(|n| lower.contains(&n.to_ascii_lowercase()))
    });
    if name_hint_hit {
        reason_codes.push(MatchReasonCode::NameHintOnly);
        matched_evidence.push("Display name hint matched (advisory only)".to_string());
        score += 2;
    }

    if hard_mismatch {
        reason_codes.push(MatchReasonCode::MissingRequiredEvidence);
        let level = if name_hint_hit || score >= 20 {
            ProtocolEvidenceLevel::Candidate
        } else {
            ProtocolEvidenceLevel::Unknown
        };
        return ProtocolMatchCandidate {
            profile_id: profile.profile_id.clone(),
            display_name: profile.display_name.clone(),
            adapter_id: profile.adapter_id.clone(),
            level,
            score,
            matched_evidence,
            missing_evidence,
            reason_codes,
        };
    }

    ProtocolMatchCandidate {
        profile_id: profile.profile_id.clone(),
        display_name: profile.display_name.clone(),
        adapter_id: profile.adapter_id.clone(),
        level: ProtocolEvidenceLevel::Matched,
        score,
        matched_evidence,
        missing_evidence,
        reason_codes,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use system_core::{DeviceCategory, HidReportSignature, InterfaceKind, PhysicalTransport};

    #[test]
    fn matches_wired_aula_and_rejects_same_device_over_ble() {
        let catalog = ProtocolCatalog::with_builtin_profiles();

        let wired_fp = DeviceFingerprint {
            schema_version: "1.0.0".to_string(),
            transport: PhysicalTransport::Usb,
            interfaces: vec![InterfaceKind::Hid],
            category: DeviceCategory::Keyboard,
            vid: Some(0x258A),
            pid: Some(0x010C),
            hid_signatures: vec![HidReportSignature {
                usage_page: 0xFF00,
                usage: 0x0001,
                interface_number: Some(1),
                input_len: 8,
                output_len: 0,
                feature_len: 520,
                report_ids: vec![0x06],
                report_entries: Vec::new(),
                access_state: None,
                descriptor_source: None,
                descriptor_sha256: None,
            }],
            name_hint: Some("AULA F87 Pro".to_string()),
            ..Default::default()
        };
        let res = catalog.match_fingerprint(&wired_fp);
        assert_eq!(res.level, ProtocolEvidenceLevel::Matched);
        assert_eq!(
            res.selected_profile_id.as_deref(),
            Some("aula.f87pro.wired_520")
        );

        // Same VID/PID & name over BLE must NOT match wired AULA profile!
        let mut ble_fp = wired_fp;
        ble_fp.transport = PhysicalTransport::BluetoothLe;
        ble_fp.interfaces = vec![InterfaceKind::Gatt];
        ble_fp.hid_signatures.clear();
        let ble_res = catalog.match_fingerprint(&ble_fp);
        assert_ne!(
            ble_res.selected_profile_id.as_deref(),
            Some("aula.f87pro.wired_520")
        );
    }

    #[test]
    fn rejects_name_only_match_without_hardware_evidence() {
        let catalog = ProtocolCatalog::with_builtin_profiles();
        let name_only = DeviceFingerprint {
            schema_version: "1.0.0".to_string(),
            transport: PhysicalTransport::BluetoothLe,
            interfaces: vec![InterfaceKind::Gatt],
            category: DeviceCategory::Keyboard,
            name_hint: Some("AULA F87 Pro Keyboard".to_string()),
            ..Default::default()
        };
        let res = catalog.match_fingerprint(&name_only);
        assert_ne!(res.level, ProtocolEvidenceLevel::Matched);
        assert!(res.selected_profile_id.is_none());
    }

    #[test]
    fn rejects_ambiguous_conflicting_profiles() {
        let mut catalog = ProtocolCatalog::empty();
        let p1_json = include_str!("../../../profiles/builtin/generic_ble_keyboard_bas.json");
        let mut p1 = parse_and_validate_profile_json(p1_json, true).unwrap();
        p1.profile_id = "vendor.a.ble".to_string();
        p1.adapter_id = "standard.ble_keyboard".to_string();

        let mut p2 = p1.clone();
        p2.profile_id = "vendor.b.ble".to_string();
        p2.adapter_id = "readonly.generic".to_string();

        catalog.profiles.push(p1);
        catalog.profiles.push(p2);

        let fp = DeviceFingerprint {
            schema_version: "1.0.0".to_string(),
            transport: PhysicalTransport::BluetoothLe,
            interfaces: vec![InterfaceKind::Gatt],
            category: DeviceCategory::Keyboard,
            gatt_service_uuids: vec!["00001812-0000-1000-8000-00805f9b34fb".to_string()],
            ..Default::default()
        };

        let res = catalog.match_fingerprint(&fp);
        assert!(res.ambiguous);
        assert_eq!(res.level, ProtocolEvidenceLevel::Candidate);
        assert!(res.selected_profile_id.is_none());
    }
}
