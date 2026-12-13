use crate::matcher::ProtocolCatalog;
use crate::profile_schema::{
    ProfileLimits, ProfileMatchRules, ProfileUiHints, ProtocolProfile,
    SUPPORTED_PROFILE_SCHEMA_VERSION, StandardReadKind,
};
use serde::{Deserialize, Serialize};
use system_core::{
    BLE_BATTERY_SERVICE_UUID, BLE_DEVICE_INFO_SERVICE_UUID, BluetoothInspectionSnapshot,
    Capability, CapabilityDecision, CapabilityState, DataProvenance, DeviceCategory,
    DeviceFingerprint, EffectScope, InterfaceKind, OperationClass, PhysicalTransport,
    ProtocolEvidenceLevel, ProtocolMatchResult, SessionGeneration, VerificationState,
    normalize_bluetooth_uuid,
};

/// Complete protocol analysis report for a selected physical device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnalysisReport {
    pub fingerprint: DeviceFingerprint,
    pub match_result: ProtocolMatchResult,
    pub capabilities: Vec<CapabilityDecision>,
    pub draft_local_profile: ProtocolProfile,
    pub missing_evidence: Vec<String>,
    pub explanations: Vec<String>,
}

/// Safe local diff between two user-authorized standard read snapshots.
/// Never triggers replay or command scanning.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StandardObservationDiff {
    pub battery_changed: bool,
    pub previous_battery: Option<u8>,
    pub current_battery: Option<u8>,
    pub added_gatt_services: Vec<String>,
    pub removed_gatt_services: Vec<String>,
    pub notes: Vec<String>,
}

pub struct ProtocolAnalyzer;

impl ProtocolAnalyzer {
    pub fn analyze(
        fingerprint: DeviceFingerprint,
        bt_snapshot: Option<&BluetoothInspectionSnapshot>,
        catalog: &ProtocolCatalog,
        generation: SessionGeneration,
    ) -> AnalysisReport {
        let match_result = catalog.match_fingerprint(&fingerprint);
        let has_trusted_vendor_write = match_result.level == ProtocolEvidenceLevel::Verified
            && match_result
                .selected_profile_id
                .as_deref()
                .and_then(|id| catalog.find_by_id(id))
                .is_some_and(|p| p.trusted_builtin && p.limits.allow_vendor_writes);

        let capabilities = evaluate_standard_capabilities(
            &fingerprint,
            bt_snapshot,
            has_trusted_vendor_write,
            generation,
        );

        let mut missing_evidence = Vec::new();
        let mut explanations = Vec::new();
        explanations.push(match_result.summary.clone());

        if let Some(best) = match_result.candidates.first() {
            for ev in &best.matched_evidence {
                explanations.push(format!("Evidence: {ev}"));
            }
            for miss in &best.missing_evidence {
                missing_evidence.push(miss.clone());
            }
        }

        // Analyze vendor-defined HID interfaces independently of GATT availability.
        let vendor_hid_sigs: Vec<_> = fingerprint
            .hid_signatures
            .iter()
            .filter(|sig| sig.usage_page >= 0xFF00)
            .collect();
        if !vendor_hid_sigs.is_empty() {
            for sig in &vendor_hid_sigs {
                explanations.push(format!(
                    "Potential manufacturer HID channel {:04X}:{:04X} (In {}B / Out {}B / Feat {}B, source: {:?}); descriptor metadata or Output report presence does not prove known protocol semantics or safe write authorization.",
                    sig.usage_page,
                    sig.usage,
                    sig.input_len,
                    sig.output_len,
                    sig.feature_len,
                    sig.descriptor_source
                ));
            }
            if !has_trusted_vendor_write {
                missing_evidence.push(
                    "Verified manufacturer command framing/protocol semantics for vendor HID channel(s)"
                        .to_string(),
                );
            }
        }

        if !has_trusted_vendor_write {
            explanations.push(
                "Manufacturer-specific RGB, keymap, and macro controls remain locked unless verified protocol evidence exists for this exact device and transport."
                    .to_string(),
            );
        }

        let draft_local_profile = build_safe_draft_profile(&fingerprint, &match_result);

        AnalysisReport {
            fingerprint,
            match_result,
            capabilities,
            draft_local_profile,
            missing_evidence,
            explanations,
        }
    }

    pub fn compare_standard_observations(
        before: &BluetoothInspectionSnapshot,
        after: &BluetoothInspectionSnapshot,
    ) -> StandardObservationDiff {
        let before_svcs: Vec<String> = before
            .gatt_services
            .iter()
            .map(|s| normalize_bluetooth_uuid(&s.uuid))
            .collect();
        let after_svcs: Vec<String> = after
            .gatt_services
            .iter()
            .map(|s| normalize_bluetooth_uuid(&s.uuid))
            .collect();

        let added_gatt_services: Vec<String> = after_svcs
            .iter()
            .filter(|s| !before_svcs.contains(s))
            .cloned()
            .collect();
        let removed_gatt_services: Vec<String> = before_svcs
            .iter()
            .filter(|s| !after_svcs.contains(s))
            .cloned()
            .collect();

        StandardObservationDiff {
            battery_changed: before.battery_percent.value != after.battery_percent.value,
            previous_battery: before.battery_percent.value,
            current_battery: after.battery_percent.value,
            added_gatt_services,
            removed_gatt_services,
            notes: vec![
                "Comparison covers user-authorized standard readouts only (zero vendor replay)."
                    .to_string(),
            ],
        }
    }
}

fn evaluate_standard_capabilities(
    fp: &DeviceFingerprint,
    bt_snapshot: Option<&BluetoothInspectionSnapshot>,
    has_trusted_vendor_write: bool,
    generation: SessionGeneration,
) -> Vec<CapabilityDecision> {
    let mut decisions = Vec::new();

    // Battery evaluation
    if let Some(bt) = bt_snapshot {
        let (state, verification, reason_code) = match bt.battery_percent.provenance {
            DataProvenance::Measured => (
                CapabilityState::supported_with("Measured standard Bluetooth battery readout"),
                VerificationState::Verified,
                "battery_measured",
            ),
            DataProvenance::Cached => (
                CapabilityState::supported_with("Cached standard Bluetooth battery readout"),
                VerificationState::Partial,
                "battery_cached",
            ),
            _ => {
                let has_bas = bt
                    .gatt_services
                    .iter()
                    .any(|s| normalize_bluetooth_uuid(&s.uuid) == BLE_BATTERY_SERVICE_UUID);
                if has_bas {
                    (
                        CapabilityState::access_denied(
                            "Battery Service (0x180F) present, but battery level read failed or was denied",
                        ),
                        VerificationState::Partial,
                        "battery_inaccessible",
                    )
                } else {
                    (
                        CapabilityState::unsupported(
                            "Standard Battery Service (0x180F) not exposed in current mode",
                        ),
                        VerificationState::Unverified,
                        "battery_not_exposed",
                    )
                }
            }
        };

        decisions.push(CapabilityDecision {
            capability: Capability::BatteryRead,
            state,
            verification,
            allowed_operations: vec![OperationClass::StandardReadOnly],
            reason_code: reason_code.to_string(),
            session_generation: generation,
            provider_id: "standard.bluetooth_bas".to_string(),
            endpoint_id: None,
            effect_scope: EffectScope::ReadOnly,
            support_mode_hint: None,
        });

        if fp.transport == PhysicalTransport::BluetoothLe {
            let gatt_state = if bt.gatt_services.is_empty() {
                CapabilityState::unknown("No accessible GATT services returned")
            } else {
                CapabilityState::supported_with(format!(
                    "{} GATT service(s) inspected",
                    bt.gatt_services.len()
                ))
            };
            decisions.push(CapabilityDecision {
                capability: Capability::GattInspect,
                state: gatt_state,
                verification: if bt.gatt_services.is_empty() {
                    VerificationState::Unverified
                } else {
                    VerificationState::Verified
                },
                allowed_operations: vec![OperationClass::StandardReadOnly],
                reason_code: "gatt_metadata_read".to_string(),
                session_generation: generation,
                provider_id: "standard.windows_gatt".to_string(),
                endpoint_id: None,
                effect_scope: EffectScope::ReadOnly,
                support_mode_hint: None,
            });
        }

        let dis_present = bt
            .gatt_services
            .iter()
            .any(|s| normalize_bluetooth_uuid(&s.uuid) == BLE_DEVICE_INFO_SERVICE_UUID)
            || bt.device_info.is_some();
        decisions.push(CapabilityDecision {
            capability: Capability::FirmwareInfo,
            state: if bt
                .device_info
                .as_ref()
                .and_then(|d| d.firmware_revision.as_ref())
                .is_some()
            {
                CapabilityState::supported_with("Standard DIS 0x2A26 firmware revision")
            } else if dis_present {
                CapabilityState::unknown(
                    "Device Information Service present without firmware string",
                )
            } else {
                CapabilityState::unsupported("No standard firmware revision service exposed")
            },
            verification: if bt
                .device_info
                .as_ref()
                .and_then(|d| d.firmware_revision.as_ref())
                .is_some()
            {
                VerificationState::Verified
            } else {
                VerificationState::Unverified
            },
            allowed_operations: vec![OperationClass::StandardReadOnly],
            reason_code: "dis_firmware_info".to_string(),
            session_generation: generation,
            provider_id: "standard.bluetooth_dis".to_string(),
            endpoint_id: None,
            effect_scope: EffectScope::ReadOnly,
            support_mode_hint: None,
        });
    }

    // HID descriptor / metadata capability (evaluated independently of GATT)
    if fp.interfaces.contains(&InterfaceKind::Hid) || !fp.hid_signatures.is_empty() {
        decisions.push(CapabilityDecision {
            capability: Capability::HidDescriptorRead,
            state: CapabilityState::supported_with(format!(
                "Windows HID metadata available ({} collection(s))",
                fp.hid_signatures.len()
            )),
            verification: VerificationState::Partial,
            allowed_operations: vec![OperationClass::StandardReadOnly],
            reason_code: "hid_metadata".to_string(),
            session_generation: generation,
            provider_id: "standard.windows_hid".to_string(),
            endpoint_id: None,
            effect_scope: EffectScope::ReadOnly,
            support_mode_hint: None,
        });
    }

    // Vendor write capabilities stay locked unless matched & verified by a trusted compiled adapter
    if !has_trusted_vendor_write {
        decisions.push(CapabilityDecision {
            capability: Capability::RgbControl,
            state: CapabilityState::unknown(
                "No verified manufacturer RGB protocol for this device/transport",
            ),
            verification: VerificationState::Unverified,
            allowed_operations: Vec::new(),
            reason_code: "unverified_vendor_protocol".to_string(),
            session_generation: generation,
            provider_id: "unassigned".to_string(),
            endpoint_id: None,
            effect_scope: EffectScope::ReadOnly,
            support_mode_hint: None,
        });
    }

    decisions
}

fn build_safe_draft_profile(
    fp: &DeviceFingerprint,
    match_result: &ProtocolMatchResult,
) -> ProtocolProfile {
    let adapter_id = match (fp.transport, fp.category) {
        (PhysicalTransport::BluetoothLe, DeviceCategory::Keyboard) => "standard.ble_keyboard",
        (PhysicalTransport::BluetoothClassic, DeviceCategory::Keyboard) => {
            "standard.bt_classic_keyboard"
        }
        _ => "readonly.generic",
    };

    let transport = if fp.transport == PhysicalTransport::Unknown {
        PhysicalTransport::Usb
    } else {
        fp.transport
    };

    let slug_base = fp
        .model
        .as_deref()
        .or(fp.name_hint.as_deref())
        .unwrap_or("device")
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect::<String>();
    let trimmed = slug_base.trim_matches('_');
    let short_slug = if trimmed.len() >= 3 {
        &trimmed[..trimmed.len().min(32)]
    } else {
        "custom_device"
    };

    let mut standard_reads = Vec::new();
    if fp.transport == PhysicalTransport::BluetoothLe {
        standard_reads.push(StandardReadKind::BleBatteryBas);
        standard_reads.push(StandardReadKind::BleDeviceInfoDis);
    } else if fp.transport == PhysicalTransport::BluetoothClassic {
        standard_reads.push(StandardReadKind::PnpBattery);
        standard_reads.push(StandardReadKind::HidMetadata);
    } else {
        standard_reads.push(StandardReadKind::HidMetadata);
    }

    ProtocolProfile {
        schema_version: SUPPORTED_PROFILE_SCHEMA_VERSION.to_string(),
        profile_id: format!("local.{short_slug}"),
        version: "1.0.0".to_string(),
        display_name: fp
            .model
            .clone()
            .or_else(|| fp.name_hint.clone())
            .unwrap_or_else(|| format!("{transport} Device")),
        category: fp.category,
        adapter_id: adapter_id.to_string(),
        trusted_builtin: false,
        transport,
        required_interfaces: fp.interfaces.clone(),
        match_rules: ProfileMatchRules {
            vid: fp.vid,
            pid: fp.pid,
            required_hid_usage_page: None,
            required_hid_usage: None,
            required_hid_feature_len: None,
            required_gatt_services: fp.gatt_service_uuids.iter().take(4).cloned().collect(),
            optional_gatt_services: Vec::new(),
            name_hints: fp.name_hint.clone().into_iter().collect(),
            require_keyboard_category: fp.category == DeviceCategory::Keyboard,
            ..Default::default()
        },
        exclusions: Vec::new(),
        layout_ref: None,
        standard_reads,
        limits: ProfileLimits {
            allow_vendor_writes: false,
            max_payload_bytes: 0,
        },
        evidence_refs: vec![match_result.summary.clone()],
        ui_hints: ProfileUiHints {
            summary:
                "Auto-generated local read-only profile; vendor writes disabled until verified."
                    .to_string(),
            badge_label: Some("Local Draft".to_string()),
        },
    }
}
