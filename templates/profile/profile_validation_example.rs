//! Reference unit test pattern for validating a new declarative device profile.
//! Copy into a crate test module (e.g. `crates/system-devices/tests/`) when adding a device.

use system_core::{
    DeviceCategory, DeviceFingerprint, InterfaceKind, PhysicalTransport, ProtocolEvidenceLevel,
};
use system_devices::{ProtocolCatalog, parse_and_validate_profile_json};

#[test]
fn validates_ble_keyboard_profile_and_negative_cases() {
    let raw = include_str!("standard_ble_battery_keyboard.json");
    let profile = parse_and_validate_profile_json(raw, false).expect("valid unsigned profile");

    let mut catalog = ProtocolCatalog::empty();
    catalog.register_local_profile(profile).unwrap();

    // 1. Positive match: BLE keyboard exposing HOGP (0x1812) + BAS (0x180F)
    let matched_fp = DeviceFingerprint {
        schema_version: "1.0.0".to_string(),
        transport: PhysicalTransport::BluetoothLe,
        interfaces: vec![InterfaceKind::Gatt],
        category: DeviceCategory::Keyboard,
        gatt_service_uuids: vec![
            "00001812-0000-1000-8000-00805f9b34fb".to_string(),
            "0000180f-0000-1000-8000-00805f9b34fb".to_string(),
        ],
        ..Default::default()
    };
    let res = catalog.match_fingerprint(&matched_fp);
    assert_eq!(res.level, ProtocolEvidenceLevel::Matched);
    assert_eq!(res.selected_profile_id.as_deref(), Some("example.ble.battery_keyboard"));

    // 2. Negative: Missing HOGP service
    let missing_service = DeviceFingerprint {
        gatt_service_uuids: vec!["0000180f-0000-1000-8000-00805f9b34fb".to_string()],
        ..matched_fp.clone()
    };
    assert_ne!(
        catalog.match_fingerprint(&missing_service).level,
        ProtocolEvidenceLevel::Matched
    );

    // 3. Negative: Wrong transport (USB instead of BLE)
    let wrong_transport = DeviceFingerprint {
        transport: PhysicalTransport::Usb,
        ..matched_fp.clone()
    };
    assert_ne!(
        catalog.match_fingerprint(&wrong_transport).level,
        ProtocolEvidenceLevel::Matched
    );

    // 4. Negative: Name-only match without GATT service evidence
    let name_only = DeviceFingerprint {
        gatt_service_uuids: Vec::new(),
        name_hint: Some("Example Keyboard".to_string()),
        ..matched_fp
    };
    assert_ne!(
        catalog.match_fingerprint(&name_only).level,
        ProtocolEvidenceLevel::Matched
    );
}
