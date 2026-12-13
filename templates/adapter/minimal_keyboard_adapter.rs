//! Minimal `DeviceAdapter` template using `MockGattTransport` and negative tests.
//! Only create a compiled Rust adapter when a device requires new verified protocol semantics.

use std::sync::atomic::AtomicBool;
use std::time::Duration;
use system_core::{
    AdapterActionKind, AdapterPlan, BLE_BATTERY_LEVEL_CHAR_UUID, BLE_BATTERY_SERVICE_UUID,
    BluetoothInspectionSnapshot, Capability, CapabilityDecision, CapabilityState, DeviceAdapter,
    DeviceFingerprint, GattCharacteristicProperties, GattCharacteristicSummary,
    GattCommunicationOutcome, GattServiceSummary, OperationClass, PairingState, PhysicalTransport,
    Result, SessionGeneration, SystemCoreError, TelemetryValue, VerificationState, sha256_hex,
};
use system_transport::{GattReadOnlyTransport, MockGattTransport};

pub struct MinimalBleKeyboardAdapter;

impl DeviceAdapter for MinimalBleKeyboardAdapter {
    fn adapter_id(&self) -> &'static str {
        "example.minimal_ble_keyboard"
    }

    fn supported_transports(&self) -> &'static [PhysicalTransport] {
        &[PhysicalTransport::BluetoothLe]
    }

    fn evaluate_capabilities(
        &self,
        fp: &DeviceFingerprint,
        session_generation: SessionGeneration,
    ) -> Vec<CapabilityDecision> {
        let has_bas = fp
            .gatt_service_uuids
            .iter()
            .any(|u| u.eq_ignore_ascii_case(BLE_BATTERY_SERVICE_UUID));
        vec![CapabilityDecision {
            capability: Capability::BatteryRead,
            state: if has_bas {
                CapabilityState::supported_with("Standard BAS 0x180F")
            } else {
                CapabilityState::unsupported("Battery Service 0x180F absent")
            },
            verification: if has_bas {
                VerificationState::Verified
            } else {
                VerificationState::Unverified
            },
            allowed_operations: if has_bas {
                vec![OperationClass::StandardReadOnly]
            } else {
                Vec::new()
            },
            reason_code: "minimal_ble_bas_check".to_string(),
            session_generation,
        }]
    }

    fn plan_action(&self, action: AdapterActionKind) -> Result<AdapterPlan> {
        match action {
            AdapterActionKind::ReadStandardTelemetry => {
                let summary = "Read standard BLE Battery Service (0x180F / 0x2A19)".to_string();
                Ok(AdapterPlan {
                    adapter_id: self.adapter_id().to_string(),
                    action,
                    plan_hash: sha256_hex(summary.as_bytes()),
                    summary,
                    persistent: false,
                    step_count: 1,
                })
            }
            _ => Err(SystemCoreError::UnsupportedCapability {
                capability: format!("{action:?}"),
                reason: "Unverified vendor writes are forbidden in minimal read-only adapter"
                    .to_string(),
            }),
        }
    }
}

#[test]
fn minimal_adapter_reads_mock_gatt_and_rejects_unverified_writes() {
    let adapter = MinimalBleKeyboardAdapter;
    assert!(adapter.plan_action(AdapterActionKind::ReadStandardTelemetry).is_ok());
    assert!(adapter.plan_action(AdapterActionKind::ApplyLighting).is_err());

    let mut mock = MockGattTransport::new();
    mock.insert_snapshot(
        "mock_ble_kbd",
        BluetoothInspectionSnapshot {
            transport: PhysicalTransport::BluetoothLe,
            paired: PairingState::Paired,
            connected: Some(true),
            is_keyboard_candidate: true,
            keyboard_evidence: vec!["HOGP 0x1812".to_string()],
            gatt_services: vec![GattServiceSummary {
                uuid: BLE_BATTERY_SERVICE_UUID.to_string(),
                standard_name: Some("Battery Service".to_string()),
                is_standard: true,
                access_outcome: GattCommunicationOutcome::Success,
                characteristics: vec![GattCharacteristicSummary {
                    uuid: BLE_BATTERY_LEVEL_CHAR_UUID.to_string(),
                    properties: GattCharacteristicProperties {
                        read: true,
                        ..Default::default()
                    },
                    descriptor_uuids: Vec::new(),
                    access_outcome: GattCommunicationOutcome::Success,
                }],
            }],
            battery_percent: TelemetryValue::measured(75, "Mock BAS 0x2A19"),
            ..Default::default()
        },
    );

    let cancel = AtomicBool::new(false);
    let snap = mock
        .inspect_selected_bluetooth_device(
            PhysicalTransport::BluetoothLe,
            "mock_ble_kbd",
            false,
            Duration::from_secs(2),
            &cancel,
        )
        .unwrap();
    assert_eq!(snap.battery_percent.value, Some(75));
    assert_eq!(mock.total_vendor_write_attempts(), 0);
}
