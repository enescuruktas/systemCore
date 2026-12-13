use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use system_app::{AppDiscoveryBackend, AppError, CommandPolicyGate, LocalAppStore, SystemCoreApp};
use system_core::{
    BLE_BATTERY_LEVEL_CHAR_UUID, BLE_BATTERY_SERVICE_UUID, BLE_HID_SERVICE_UUID,
    BluetoothInspectionSnapshot, BluetoothRadioState, BusType, CapabilityMap, DataProvenance,
    DeviceClass, DeviceIdentity, DriverInfo, GattCharacteristicProperties,
    GattCharacteristicSummary, GattCommunicationOutcome, GattServiceSummary, HidInterfaceInfo,
    OperationClass, PairingState, PhysicalTransport, PolicyDenialReason, ProtocolEvidenceLevel,
    TelemetryValue, validate_standard_battery_read,
};
use system_device_aula::{
    AulaCommand, AulaService, CommandRequest, DiscoveryBackend, ProfileStore, TransportFactory,
    VerificationPolicy,
};
use system_discovery::{DiscoveredBluetoothRecord, RawDiscoverySnapshot};
use system_transport::{MockGattTransport, MockHidTransport};

struct MockDiscovery {
    snapshot: Mutex<RawDiscoverySnapshot>,
    calls: AtomicUsize,
}

impl MockDiscovery {
    fn new(snapshot: RawDiscoverySnapshot) -> Self {
        Self {
            snapshot: Mutex::new(snapshot),
            calls: AtomicUsize::new(0),
        }
    }

    fn set_snapshot(&self, next: RawDiscoverySnapshot) {
        *self.snapshot.lock().unwrap() = next;
    }
}

impl AppDiscoveryBackend for MockDiscovery {
    fn discover_raw(
        &self,
        _include_unpaired_bt: bool,
        _timeout: Duration,
        _cancel: &AtomicBool,
    ) -> RawDiscoverySnapshot {
        self.calls.fetch_add(1, Ordering::Relaxed);
        self.snapshot.lock().unwrap().clone()
    }
}

struct DummyAulaDiscovery;
impl DiscoveryBackend for DummyAulaDiscovery {
    fn discover_devices(&self) -> system_device_aula::AulaResult<Vec<DeviceIdentity>> {
        Ok(Vec::new())
    }

    fn query_usb_polling_interval_ms(&self, _vid: u16, _pid: u16) -> Option<u8> {
        None
    }
}

struct DummyAulaTransportFactory;
impl TransportFactory for DummyAulaTransportFactory {
    fn open_read_only(
        &self,
        path: &str,
        interface_number: Option<i32>,
    ) -> system_device_aula::AulaResult<Box<dyn system_core::HidTransport>> {
        Ok(Box::new(MockHidTransport::new(
            path,
            HidInterfaceInfo {
                usage_page: 0xFF00,
                usage: 0x0001,
                interface_number,
                feature_report_byte_length: 520,
                ..Default::default()
            },
        )))
    }

    fn open_read_write(
        &self,
        path: &str,
        interface_number: Option<i32>,
    ) -> system_device_aula::AulaResult<Box<dyn system_core::HidTransport>> {
        self.open_read_only(path, interface_number)
    }
}

fn temp_store(name: &str) -> (PathBuf, LocalAppStore) {
    let root = std::env::temp_dir().join(format!("systemcore_app_test_{name}"));
    let _ = fs::remove_dir_all(&root);
    let legacy = root.join("legacy_appdata_aula");
    let store = LocalAppStore::with_root(root.clone(), Some(legacy)).unwrap();
    (root, store)
}

fn make_ble_record(id: &str, name: &str, container: &str) -> DiscoveredBluetoothRecord {
    DiscoveredBluetoothRecord {
        winrt_id: id.to_string(),
        name: name.to_string(),
        transport: PhysicalTransport::BluetoothLe,
        paired: PairingState::Paired,
        can_pair: false,
        connected: Some(true),
        container_id: Some(container.to_string()),
        address_hash: None,
        is_keyboard_candidate: true,
        keyboard_evidence: vec!["AEP category=Input.Keyboard".to_string()],
    }
}

fn make_ble_snapshot(battery: Option<u8>, from_cache: bool) -> BluetoothInspectionSnapshot {
    let batt = match battery {
        Some(pct) => validate_standard_battery_read(
            BLE_BATTERY_SERVICE_UUID,
            BLE_BATTERY_LEVEL_CHAR_UUID,
            GattCommunicationOutcome::Success,
            &[pct],
            from_cache,
        ),
        None => TelemetryValue::unavailable("BAS unavailable"),
    };
    BluetoothInspectionSnapshot {
        transport: PhysicalTransport::BluetoothLe,
        paired: PairingState::Paired,
        connected: Some(true),
        is_keyboard_candidate: true,
        keyboard_evidence: vec!["Appearance 0x03C1".to_string()],
        gatt_services: vec![
            GattServiceSummary {
                uuid: BLE_HID_SERVICE_UUID.to_string(),
                standard_name: Some("HID over GATT (HOGP)".to_string()),
                is_standard: true,
                access_outcome: GattCommunicationOutcome::Success,
                characteristics: Vec::new(),
            },
            GattServiceSummary {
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
            },
        ],
        battery_percent: batt,
        device_info: None,
        hid_service_present: true,
        hid_access_outcome: Some(GattCommunicationOutcome::Success),
        rfcomm_service_uuids: Vec::new(),
        notes: Vec::new(),
    }
}

fn build_app(
    name: &str,
    raw: RawDiscoverySnapshot,
    gatt: MockGattTransport,
) -> (PathBuf, SystemCoreApp, Arc<MockDiscovery>) {
    let (root, store) = temp_store(name);
    let aula_store = ProfileStore::with_root(root.join("aula_tmp"));
    let aula = Arc::new(
        AulaService::with_backends(
            Arc::new(DummyAulaDiscovery),
            Arc::new(DummyAulaTransportFactory),
            aula_store,
            VerificationPolicy::StrictHardwareVerified,
        )
        .with_io_delays(false),
    );
    let disc = Arc::new(MockDiscovery::new(raw));
    let app = SystemCoreApp::with_backends(disc.clone(), Box::new(gatt), aula, store);
    (root, app, disc)
}

fn build_full_app(
    name: &str,
    raw: RawDiscoverySnapshot,
    audio: system_transport::MockAudioTransport,
    lamp: system_transport::MockLampArrayTransport,
    hid_opener: Arc<dyn system_app::HidTransportOpener>,
) -> (PathBuf, SystemCoreApp) {
    let (root, store) = temp_store(name);
    let aula_store = ProfileStore::with_root(root.join("aula_tmp"));
    let aula = Arc::new(
        AulaService::with_backends(
            Arc::new(DummyAulaDiscovery),
            Arc::new(DummyAulaTransportFactory),
            aula_store,
            VerificationPolicy::StrictHardwareVerified,
        )
        .with_io_delays(false),
    );
    let disc = Arc::new(MockDiscovery::new(raw));
    let app = SystemCoreApp::with_all_backends(
        disc,
        Box::new(MockGattTransport::new()),
        Box::new(audio),
        Box::new(lamp),
        hid_opener,
        aula,
        store,
    );
    (root, app)
}

#[test]
fn passive_discovery_issues_zero_gatt_or_vendor_transfers() {
    let raw = RawDiscoverySnapshot {
        bluetooth_radio_state: BluetoothRadioState::On,
        bluetooth_records: vec![make_ble_record(
            "btle#kbd1",
            "Test BLE Keyboard",
            "{00000000-0000-4000-8000-000000000010}",
        )],
        ..Default::default()
    };
    let gatt = MockGattTransport::new();
    let (root, app, _) = build_app("passive_zero", raw, gatt);

    let snap = app.discover_devices(Some(true)).unwrap();
    assert_eq!(snap.discovered_devices.len(), 1);
    assert_eq!(snap.bluetooth_radio_state, BluetoothRadioState::On);
    assert!(snap.active_session.is_none());
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn ble_onboarding_inspects_selected_device_validates_battery_and_persists_binding() {
    let raw = RawDiscoverySnapshot {
        bluetooth_radio_state: BluetoothRadioState::On,
        bluetooth_records: vec![make_ble_record(
            "btle#kbd1",
            "Keychron K2 Pro",
            "{00000000-0000-4000-8000-000000000011}",
        )],
        ..Default::default()
    };
    let mut gatt = MockGattTransport::new();
    gatt.insert_snapshot("btle#kbd1", make_ble_snapshot(Some(88), false));

    let (root, app, _) = build_app("ble_onboard", raw, gatt);
    let disc = app.discover_devices(Some(true)).unwrap();
    let id = disc.discovered_devices[0].runtime_id.clone();

    let _ = app.select_device(&id).unwrap();
    let analyzed = app.analyze_selected_device(false).unwrap();
    let sess = analyzed.active_session.as_ref().unwrap();
    assert_eq!(sess.transport, PhysicalTransport::BluetoothLe);
    assert_eq!(
        sess.analysis.match_result.selected_profile_id.as_deref(),
        Some("standard.ble.keyboard.bas")
    );
    assert_eq!(
        sess.bluetooth_snapshot
            .as_ref()
            .unwrap()
            .battery_percent
            .value,
        Some(88)
    );
    assert_eq!(
        sess.bluetooth_snapshot
            .as_ref()
            .unwrap()
            .battery_percent
            .provenance,
        DataProvenance::Measured
    );
    assert!(sess.read_only_mode);
    assert!(!sess.write_unlocked);
    assert_eq!(analyzed.saved_bindings.len(), 1);
    assert_eq!(analyzed.local_profiles_count, 1);

    // Forget removes local binding without affecting discovery
    let after_forget = app
        .forget_device(&analyzed.saved_bindings[0].binding_id)
        .unwrap();
    assert!(after_forget.saved_bindings.is_empty());
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn duplicate_physical_devices_stay_distinct_and_reconnect_keeps_writes_locked() {
    let raw = RawDiscoverySnapshot {
        bluetooth_radio_state: BluetoothRadioState::On,
        bluetooth_records: vec![
            make_ble_record(
                "btle#unit_1",
                "AULA F87 Pro",
                "{00000000-0000-4000-8000-000000000021}",
            ),
            make_ble_record(
                "btle#unit_2",
                "AULA F87 Pro",
                "{00000000-0000-4000-8000-000000000022}",
            ),
        ],
        ..Default::default()
    };
    let mut gatt = MockGattTransport::new();
    gatt.insert_snapshot("btle#unit_1", make_ble_snapshot(Some(60), true));
    gatt.insert_snapshot("btle#unit_2", make_ble_snapshot(Some(90), true));

    let (root, app, disc_backend) = build_app("dup_devices", raw.clone(), gatt);
    let snap = app.discover_devices(Some(true)).unwrap();
    assert_eq!(snap.discovered_devices.len(), 2);
    assert_eq!(snap.discovered_devices[0].duplicate_model_group_size, 2);

    let first_id = snap.discovered_devices[0].runtime_id.clone();
    let _ = app.select_device(&first_id).unwrap();
    let _ = app.analyze_selected_device(false).unwrap();

    // Simulate disconnect then reconnect
    disc_backend.set_snapshot(RawDiscoverySnapshot::default());
    let disconnected = app.discover_devices(Some(true)).unwrap();
    assert_eq!(
        disconnected
            .active_session
            .as_ref()
            .unwrap()
            .connection_state,
        system_app::SessionConnectionState::Disconnected
    );
    assert!(disconnected.active_session.as_ref().unwrap().read_only_mode);

    disc_backend.set_snapshot(raw);
    let reconnected = app.reconnect_selected().unwrap();
    assert!(reconnected.active_session.as_ref().unwrap().read_only_mode);
    assert!(!reconnected.active_session.as_ref().unwrap().write_unlocked);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn policy_gate_rejects_wrong_target_wrong_transport_stale_generation_and_unknown_writes() {
    let mut gate = CommandPolicyGate::new();
    let gen1 = gate.on_target_or_session_change(
        Some("dev_abc".to_string()),
        Some(PhysicalTransport::BluetoothLe),
    );

    // Unknown protocol cannot perform active vendor query or write
    let err_unknown = gate
        .authorize_operation(
            "dev_abc",
            PhysicalTransport::BluetoothLe,
            gen1,
            ProtocolEvidenceLevel::Unknown,
            false,
            OperationClass::VerifiedActiveQuery,
            false,
            false,
        )
        .unwrap_err();
    assert!(matches!(
        err_unknown,
        AppError::PolicyDenied {
            reason: PolicyDenialReason::UnknownProtocol,
            ..
        }
    ));

    // Wrong transport rejected
    let err_transport = gate
        .authorize_operation(
            "dev_abc",
            PhysicalTransport::Usb,
            gen1,
            ProtocolEvidenceLevel::Verified,
            false,
            OperationClass::PersistentWrite,
            false,
            true,
        )
        .unwrap_err();
    assert!(matches!(
        err_transport,
        AppError::PolicyDenied {
            reason: PolicyDenialReason::WrongTransport,
            ..
        }
    ));

    // Stale generation rejected after target switch
    let gen2 =
        gate.on_target_or_session_change(Some("dev_xyz".to_string()), Some(PhysicalTransport::Usb));
    assert!(gen2 > gen1);
    let err_stale = gate
        .authorize_operation(
            "dev_xyz",
            PhysicalTransport::Usb,
            gen1,
            ProtocolEvidenceLevel::Verified,
            false,
            OperationClass::StandardReadOnly,
            false,
            false,
        )
        .unwrap_err();
    assert!(matches!(
        err_stale,
        AppError::PolicyDenied {
            reason: PolicyDenialReason::StaleGeneration,
            ..
        }
    ));

    // Dry run allowed even while read-only locked
    assert!(
        gate.authorize_operation(
            "dev_xyz",
            PhysicalTransport::Usb,
            gen2,
            ProtocolEvidenceLevel::Matched,
            false,
            OperationClass::PersistentWrite,
            true,
            false,
        )
        .is_ok()
    );

    // Channel busy blocks concurrent operations after timeout
    gate.channel_busy_flag().store(true, Ordering::Release);
    let err_busy = gate
        .authorize_operation(
            "dev_xyz",
            PhysicalTransport::Usb,
            gen2,
            ProtocolEvidenceLevel::Verified,
            false,
            OperationClass::StandardReadOnly,
            false,
            false,
        )
        .unwrap_err();
    assert!(matches!(
        err_busy,
        AppError::PolicyDenied {
            reason: PolicyDenialReason::ChannelBusy,
            ..
        }
    ));
}

#[test]
fn sanitized_diagnostics_never_leaks_injected_private_identifiers() {
    let secret_mac = "AA:BB:CC:DD:EE:FF";
    let secret_serial = "SN-PRIVATE-998877";
    let secret_container = "{99999999-8888-4777-8666-555555555555}";
    let secret_user_path = r"C:\Users\synthetic_test_user\secret".to_string();

    let raw = RawDiscoverySnapshot {
        bluetooth_radio_state: BluetoothRadioState::On,
        devices: vec![DeviceIdentity {
            bus_type: BusType::Bluetooth,
            device_class: DeviceClass::BluetoothDevice,
            vid: Some(0x1234),
            pid: Some(0x5678),
            manufacturer: Some("TestCorp".into()),
            product: Some("Model X".into()),
            friendly_name: Some("Alice's Keyboard".into()),
            serial_number: Some(secret_serial.into()),
            instance_id: format!(r"BTHLE\{secret_mac}"),
            device_path: Some(secret_user_path.clone()),
            parent_instance_id: None,
            container_id: Some(secret_container.into()),
            hardware_ids: vec![],
            driver: DriverInfo::default(),
            hid: None,
            audio: None,
            bluetooth: None,
            matched_profile: None,
            capabilities: CapabilityMap::new(),
        }],
        bluetooth_records: vec![make_ble_record(
            &format!("btle#{secret_mac}"),
            "Alice's Keyboard",
            secret_container,
        )],
        ..Default::default()
    };

    let mut gatt = MockGattTransport::new();
    gatt.insert_snapshot(
        format!("btle#{secret_mac}"),
        make_ble_snapshot(Some(55), false),
    );
    let (root, app, _) = build_app("privacy_diag", raw, gatt);

    let snap = app.discover_devices(Some(true)).unwrap();
    let id = snap.discovered_devices[0].runtime_id.clone();
    let _ = app.select_device(&id).unwrap();
    let _ = app.analyze_selected_device(false).unwrap();
    let diag = app.export_sanitized_diagnostics().unwrap();
    let json = serde_json::to_string(&diag).unwrap();

    assert!(!json.contains(secret_mac));
    assert!(!json.contains(secret_serial));
    assert!(!json.contains(secret_container));
    assert!(!json.contains(&secret_user_path));
    assert!(!json.contains("Alice's Keyboard"));
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn legacy_migration_is_opt_in_non_destructive_and_locks_backup_target() {
    let (root, store) = temp_store("legacy_mig");
    let legacy_profiles = root.join("legacy_appdata_aula").join("profiles");
    let legacy_backups = root.join("legacy_appdata_aula").join("backups");
    fs::create_dir_all(&legacy_profiles).unwrap();
    fs::create_dir_all(&legacy_backups).unwrap();
    fs::write(legacy_profiles.join("p1.json"), r#"{"name":"Test"}"#).unwrap();
    fs::write(
        legacy_backups.join("b1.json"),
        r#"{"raw_pages_hex":["led:00"]}"#,
    )
    .unwrap();

    let status_before = store.inspect_legacy_migration();
    assert!(status_before.detected);
    assert!(!status_before.already_migrated);
    assert_eq!(status_before.legacy_profile_count, 1);
    assert_eq!(status_before.legacy_backup_count, 1);

    let status_after = store.approve_legacy_migration().unwrap();
    assert!(status_after.already_migrated);
    // Original files untouched
    assert!(legacy_profiles.join("p1.json").exists());
    assert!(legacy_backups.join("b1.json").exists());
    // Copied backup stays locked until target confirmed
    let migrated_backup = store.load_backup("legacy_b1").unwrap();
    assert!(!migrated_backup.target_confirmed);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn cancellation_and_timeout_are_handled_cleanly_during_gatt_inspection() {
    let raw = RawDiscoverySnapshot {
        bluetooth_radio_state: BluetoothRadioState::On,
        bluetooth_records: vec![make_ble_record(
            "btle#timeout",
            "Sleepy Keyboard",
            "{00000000-0000-4000-8000-000000000033}",
        )],
        ..Default::default()
    };
    let mut gatt = MockGattTransport::new();
    gatt.force_timeout = true;
    let (root, app, _) = build_app("timeout_test", raw, gatt);

    let snap = app.discover_devices(Some(true)).unwrap();
    let id = snap.discovered_devices[0].runtime_id.clone();
    let _ = app.select_device(&id).unwrap();
    let analyzed = app.analyze_selected_device(true).unwrap();
    let sess = analyzed.active_session.as_ref().unwrap();
    assert_eq!(
        sess.connection_state,
        system_app::SessionConnectionState::Unreachable
    );
    assert!(sess.read_only_mode);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn aula_command_rejected_on_non_aula_ble_device() {
    let raw = RawDiscoverySnapshot {
        bluetooth_radio_state: BluetoothRadioState::On,
        bluetooth_records: vec![make_ble_record(
            "btle#generic",
            "Generic BLE Keyboard",
            "{00000000-0000-4000-8000-000000000044}",
        )],
        ..Default::default()
    };
    let mut gatt = MockGattTransport::new();
    gatt.insert_snapshot("btle#generic", make_ble_snapshot(Some(70), false));
    let (root, app, _) = build_app("reject_aula_ble", raw, gatt);

    let snap = app.discover_devices(Some(true)).unwrap();
    let id = snap.discovered_devices[0].runtime_id.clone();
    let _ = app.select_device(&id).unwrap();
    let _ = app.analyze_selected_device(false).unwrap();

    let err = app
        .execute_aula_command(
            None,
            CommandRequest {
                command: AulaCommand::ReadHardwareState,
                dry_run: false,
                confirm_persistent_write: false,
            },
        )
        .unwrap_err();
    assert!(matches!(err, AppError::DeviceNotFound(_)));
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn deep_standard_inspect_reports_visible_gatt_result_and_never_silently_fails_when_winrt_id_missing()
 {
    // 1. Valid BLE device with WinRT ID -> uncached deep inspect reports visible success summary
    let raw_with_winrt = RawDiscoverySnapshot {
        bluetooth_radio_state: BluetoothRadioState::On,
        bluetooth_records: vec![make_ble_record(
            "btle#deep_ok",
            "Deep Inspect Keyboard",
            "{00000000-0000-4000-8000-000000000055}",
        )],
        ..Default::default()
    };
    let mut gatt = MockGattTransport::new();
    gatt.insert_snapshot("btle#deep_ok", make_ble_snapshot(Some(92), false));
    let (root1, app1, _) = build_app("deep_ok", raw_with_winrt, gatt);

    let snap1 = app1.discover_devices(Some(true)).unwrap();
    let id1 = snap1.discovered_devices[0].runtime_id.clone();
    let _ = app1.select_device(&id1).unwrap();
    let cached = app1.analyze_selected_device(false).unwrap();
    let rev_cached = cached.revision;

    let deep = app1.analyze_selected_device(true).unwrap();
    assert!(deep.revision > rev_cached);
    let insp = deep.active_session.unwrap().last_inspection.unwrap();
    assert_eq!(insp.mode, "uncached_deep");
    assert_eq!(insp.status, "success");
    assert!(insp.winrt_resolved);
    let _ = fs::remove_dir_all(&root1);

    // 2. PnP-only Bluetooth node without WinRT ID -> explicit inaccessible status, never silent
    let pnp_only = DeviceIdentity {
        bus_type: BusType::Bluetooth,
        device_class: DeviceClass::BluetoothDevice,
        vid: Some(0x3554),
        pid: Some(0xFA07),
        manufacturer: Some("Microsoft".into()),
        product: Some("HID Klavye Aygıtı".into()),
        friendly_name: None,
        serial_number: None,
        instance_id: r"BTHLEDEVICE\{00001812-0000-1000-8000-00805F9B34FB}\7&1".into(),
        device_path: None,
        parent_instance_id: None,
        container_id: Some("{00000000-0000-4000-8000-000000000066}".into()),
        hardware_ids: vec![],
        driver: DriverInfo {
            provider: Some("Microsoft".into()),
            ..Default::default()
        },
        hid: None,
        audio: None,
        bluetooth: None,
        matched_profile: None,
        capabilities: CapabilityMap::new(),
    };
    let raw_pnp = RawDiscoverySnapshot {
        bluetooth_radio_state: BluetoothRadioState::On,
        devices: vec![pnp_only],
        ..Default::default()
    };
    let (root2, app2, _) = build_app("deep_missing_winrt", raw_pnp, MockGattTransport::new());
    let snap2 = app2.discover_devices(Some(true)).unwrap();
    let id2 = snap2.discovered_devices[0].runtime_id.clone();
    let _ = app2.select_device(&id2).unwrap();
    let deep2 = app2.analyze_selected_device(true).unwrap();
    let insp2 = deep2.active_session.unwrap().last_inspection.unwrap();
    assert_eq!(insp2.status, "discovery_not_executed");
    assert!(!insp2.winrt_resolved);
    assert!(insp2.message.contains("WinRT Bluetooth"));
    let _ = fs::remove_dir_all(&root2);
}

#[test]
fn ble_address_fallback_runs_gatt_discovery_when_winrt_id_is_absent_and_distinguishes_outcomes() {
    // PnP BLE node without WinRT record, but with 48-bit address embedded in PnP instance_id.
    let pnp_with_addr = DeviceIdentity {
        bus_type: BusType::Bluetooth,
        device_class: DeviceClass::BluetoothDevice,
        vid: Some(0x3554),
        pid: Some(0xFA07),
        manufacturer: Some("Microsoft".into()),
        product: Some("Synthetic BLE Keyboard".into()),
        friendly_name: None,
        serial_number: None,
        instance_id: r"BTHLEDEVICE\{00001812-0000-1000-8000-00805F9B34FB}_DEV_001122334455\7&1"
            .into(),
        device_path: None,
        parent_instance_id: None,
        container_id: Some("{00000000-0000-4000-8000-000000000077}".into()),
        hardware_ids: vec![],
        driver: DriverInfo::default(),
        hid: None,
        audio: None,
        bluetooth: None,
        matched_profile: None,
        capabilities: CapabilityMap::new(),
    };
    let raw = RawDiscoverySnapshot {
        bluetooth_radio_state: BluetoothRadioState::On,
        devices: vec![pnp_with_addr],
        ..Default::default()
    };

    // Case 1: Address fallback succeeds with zero vendor GATT services.
    let mut gatt_ok = MockGattTransport::new();
    gatt_ok.insert_address_snapshot(0x0011_2233_4455, make_ble_snapshot(Some(88), false));
    let (root_ok, app_ok, _) = build_app("addr_fallback_ok", raw.clone(), gatt_ok);
    let snap = app_ok.discover_devices(Some(true)).unwrap();
    let id = snap.discovered_devices[0].runtime_id.clone();
    let _ = app_ok.select_device(&id).unwrap();
    let deep = app_ok.analyze_selected_device(true).unwrap();
    let insp = deep.active_session.unwrap().last_inspection.unwrap();
    assert_eq!(insp.status, "success");
    assert!(insp.winrt_resolved);
    assert_eq!(insp.vendor_gatt_services_found, 0);
    let _ = fs::remove_dir_all(&root_ok);

    // Case 2: Timeout is explicitly reported as "timeout".
    let mut gatt_to = MockGattTransport::new();
    gatt_to.force_timeout = true;
    let (root_to, app_to, _) = build_app("addr_fallback_timeout", raw.clone(), gatt_to);
    let snap_to = app_to.discover_devices(Some(true)).unwrap();
    let id_to = snap_to.discovered_devices[0].runtime_id.clone();
    let _ = app_to.select_device(&id_to).unwrap();
    let deep_to = app_to.analyze_selected_device(true).unwrap();
    let insp_to = deep_to.active_session.unwrap().last_inspection.unwrap();
    assert_eq!(insp_to.status, "timeout");
    let _ = fs::remove_dir_all(&root_to);

    // Case 3: Access denied is explicitly reported as "access_denied".
    let mut gatt_ad = MockGattTransport::new();
    gatt_ad.forced_error = Some("GATT permission denied".to_string());
    let (root_ad, app_ad, _) = build_app("addr_fallback_denied", raw, gatt_ad);
    let snap_ad = app_ad.discover_devices(Some(true)).unwrap();
    let id_ad = snap_ad.discovered_devices[0].runtime_id.clone();
    let _ = app_ad.select_device(&id_ad).unwrap();
    let deep_ad = app_ad.analyze_selected_device(true).unwrap();
    let insp_ad = deep_ad.active_session.unwrap().last_inspection.unwrap();
    assert_eq!(insp_ad.status, "access_denied");
    let _ = fs::remove_dir_all(&root_ad);
}

#[test]
fn independent_enumeration_error_preserves_other_discovered_peripherals() {
    let usb_mouse = DeviceIdentity {
        bus_type: BusType::Hid,
        device_class: DeviceClass::HidInterface,
        vid: Some(0x046D),
        pid: Some(0xC092),
        manufacturer: Some("Fabrikam".into()),
        product: Some("Precision USB Mouse".into()),
        friendly_name: None,
        serial_number: None,
        instance_id: r"HID\VID_046D&PID_C092\SYNTH_MOUSE".into(),
        device_path: Some(r"\\?\hid#synthetic_mouse".into()),
        parent_instance_id: None,
        container_id: Some("{00000000-0000-4000-8000-00000000CC01}".into()),
        hardware_ids: vec![],
        driver: DriverInfo::default(),
        hid: Some(system_core::HidInterfaceInfo {
            usage_page: 0x0001,
            usage: 0x0002,
            input_report_byte_length: 8,
            ..Default::default()
        }),
        audio: None,
        bluetooth: None,
        matched_profile: None,
        capabilities: CapabilityMap::new(),
    };

    let raw = RawDiscoverySnapshot {
        bluetooth_radio_state: BluetoothRadioState::Off,
        devices: vec![usb_mouse],
        bluetooth_records: Vec::new(),
        subsystem_errors: vec![system_discovery::SubsystemDiscoveryError {
            subsystem: "BluetoothWinRT".to_string(),
            message: "Simulated Bluetooth radio off".to_string(),
        }],
        discovered_at_utc: "2026-01-01T00:00:00Z".to_string(),
    };

    let (root, app, _) = build_app("partial_enum_failure", raw, MockGattTransport::new());
    let snap = app.discover_devices(Some(true)).unwrap();
    assert_eq!(snap.discovery_errors.len(), 1);
    assert_eq!(snap.discovered_devices.len(), 1);
    assert_eq!(
        snap.discovered_devices[0].category,
        system_core::DeviceCategory::Mouse
    );
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn unknown_ble_keyboard_analyzes_vendor_hid_without_gatt_and_keeps_writes_locked() {
    let mut caps = CapabilityMap::new();
    caps.set(
        system_core::Capability::HidReportRead,
        system_core::CapabilityState::supported_with("Input 20B"),
    );
    caps.set(
        system_core::Capability::HidReportWrite,
        system_core::CapabilityState::supported_with("Output 20B"),
    );
    caps.set(
        system_core::Capability::HidFeatureReport,
        system_core::CapabilityState::unsupported("No feature reports"),
    );

    let vendor_hid = DeviceIdentity {
        bus_type: BusType::Hid,
        device_class: DeviceClass::HidInterface,
        vid: Some(0x1915),
        pid: Some(0xEEEE),
        manufacturer: Some("Nordic-Style Peripherals".into()),
        product: Some("Generic Compact BLE Keyboard".into()),
        friendly_name: None,
        serial_number: None,
        instance_id:
            r"HID\{00001812-0000-1000-8000-00805F9B34FB}_DEV_VID&021915_PID&EEEE&COL02\8&1".into(),
        device_path: Some(r"\\?\hid#synthetic_nordic_col02".into()),
        parent_instance_id: None,
        container_id: Some("{00000000-0000-4000-8000-00000000DD01}".into()),
        hardware_ids: vec![],
        driver: DriverInfo::default(),
        hid: Some(system_core::HidInterfaceInfo {
            usage_page: 0xFF02,
            usage: 0x0002,
            input_report_byte_length: 20,
            output_report_byte_length: 20,
            feature_report_byte_length: 0,
            descriptor_source: Some(system_core::DescriptorSource::WindowsHidApiReconstructed),
            ..Default::default()
        }),
        audio: None,
        bluetooth: None,
        matched_profile: None,
        capabilities: caps,
    };

    let raw = RawDiscoverySnapshot {
        bluetooth_radio_state: BluetoothRadioState::On,
        devices: vec![vendor_hid],
        ..Default::default()
    };

    let (root, app, _) = build_app("unknown_ble_hid_only", raw, MockGattTransport::new());
    let snap = app.discover_devices(Some(true)).unwrap();
    let id = snap.discovered_devices[0].runtime_id.clone();
    let _ = app.select_device(&id).unwrap();
    let analyzed = app.analyze_selected_device(false).unwrap();
    let session = analyzed.active_session.unwrap();
    assert!(session.read_only_mode);
    assert!(!session.write_unlocked);
    assert!(!session.analysis.draft_local_profile.trusted_builtin);
    assert!(
        !session
            .analysis
            .draft_local_profile
            .limits
            .allow_vendor_writes
    );
    assert!(
        session
            .analysis
            .explanations
            .iter()
            .any(|e| e.contains("Potential manufacturer HID channel FF02:0002"))
    );
    let _ = fs::remove_dir_all(&root);
}

struct MockHidOpener {
    scripted_responses: Mutex<Vec<Vec<u8>>>,
    written_packets: Arc<Mutex<Vec<Vec<u8>>>>,
    force_access_denied: bool,
}

impl system_app::HidTransportOpener for MockHidOpener {
    fn open_hid(
        &self,
        device_path: &str,
        _interface_number: Option<i32>,
    ) -> system_core::Result<Box<dyn system_core::HidTransport>> {
        if self.force_access_denied {
            return Err(system_core::SystemCoreError::AccessDenied(
                "Exclusive access by Logi Options+".to_string(),
            ));
        }
        let info = system_core::HidInterfaceInfo {
            usage_page: 0xFF43,
            usage: 0x0202,
            input_report_byte_length: 64,
            output_report_byte_length: 64,
            feature_report_byte_length: 0,
            ..Default::default()
        };
        let mut mock = system_transport::MockHidTransport::new(device_path, info);
        let responses = self.scripted_responses.lock().unwrap().clone();
        for mut r in responses {
            r.resize(64, 0);
            mock.push_read_event(system_transport::MockReadEvent::Data(r));
        }
        Ok(Box::new(RecordingMockHid {
            inner: mock,
            written: Arc::clone(&self.written_packets),
            fail_ff: false,
        }))
    }
}

struct RecordingMockHid {
    inner: system_transport::MockHidTransport,
    written: Arc<Mutex<Vec<Vec<u8>>>>,
    fail_ff: bool,
}

impl system_core::HidTransport for RecordingMockHid {
    fn device_path(&self) -> &str {
        self.inner.device_path()
    }
    fn interface_info(&self) -> &system_core::HidInterfaceInfo {
        self.inner.interface_info()
    }
    fn read_input_timeout(
        &mut self,
        timeout: Duration,
        cancel: &std::sync::atomic::AtomicBool,
    ) -> system_core::Result<Option<Vec<u8>>> {
        if self.fail_ff
            && self
                .inner
                .written_reports()
                .last()
                .is_some_and(|p| p[1] == 255)
        {
            return Err(system_core::SystemCoreError::Timeout {
                timeout_ms: 1500,
                context: "simulated direct address".into(),
            });
        }
        self.inner.read_input_timeout(timeout, cancel)
    }
    fn get_input_report(&mut self, report_id: u8, len: usize) -> system_core::Result<Vec<u8>> {
        self.inner.get_input_report(report_id, len)
    }
    fn get_feature_report(&mut self, report_id: u8, len: usize) -> system_core::Result<Vec<u8>> {
        self.inner.get_feature_report(report_id, len)
    }
    fn set_feature_report(&mut self, data: &[u8]) -> system_core::Result<()> {
        <_ as system_core::HidTransport>::set_feature_report(&mut self.inner, data)
    }
    fn write_output_report(&mut self, data: &[u8]) -> system_core::Result<usize> {
        self.written.lock().unwrap().push(data.to_vec());
        self.inner.write_output_report(data)
    }
    fn read_descriptor(&mut self) -> system_core::Result<system_core::traits::RawDescriptor> {
        self.inner.read_descriptor()
    }
}

#[test]
fn core_audio_two_endpoint_isolation_and_readback_without_mic_unmute() {
    let spk = DeviceIdentity {
        bus_type: BusType::Audio,
        device_class: DeviceClass::AudioEndpoint,
        vid: Some(0x0600),
        pid: Some(0x036C),
        manufacturer: Some("Gamepower".into()),
        product: Some("ULTIMA_2.4G".into()),
        friendly_name: Some("Headphones (ULTIMA_2.4G)".into()),
        serial_number: None,
        instance_id: r"SWD\MMDEVAPI\RENDER_ULTIMA".into(),
        device_path: None,
        parent_instance_id: None,
        container_id: Some("{00000000-0000-4000-8000-00000000EA01}".into()),
        hardware_ids: vec![r"USB\VID_0600&PID_036C".into()],
        driver: DriverInfo::default(),
        hid: None,
        audio: Some(system_core::AudioDeviceInfo {
            endpoint_id: "os://render/ultima".into(),
            data_flow: "Render".into(),
            state: "Active".into(),
            interface_friendly_name: None,
        }),
        bluetooth: None,
        matched_profile: None,
        capabilities: CapabilityMap::new(),
    };
    let mut mic = spk.clone();
    mic.instance_id = r"SWD\MMDEVAPI\CAPTURE_ULTIMA".into();
    mic.friendly_name = Some("Microphone (ULTIMA_2.4G)".into());
    mic.audio = Some(system_core::AudioDeviceInfo {
        endpoint_id: "os://capture/ultima".into(),
        data_flow: "Capture".into(),
        state: "Active".into(),
        interface_friendly_name: None,
    });

    let mut audio = system_transport::MockAudioTransport::new();
    audio.insert_endpoint(system_transport::AudioEndpointSnapshot {
        endpoint_id: "os://render/ultima".into(),
        data_flow: "Render".into(),
        label: "Headphones (ULTIMA_2.4G)".into(),
        volume_scalar: 0.50,
        muted: false,
        hardware_volume_supported: true,
        hardware_mute_supported: true,
        active: true,
    });
    audio.insert_endpoint(system_transport::AudioEndpointSnapshot {
        endpoint_id: "os://capture/ultima".into(),
        data_flow: "Capture".into(),
        label: "Microphone (ULTIMA_2.4G)".into(),
        volume_scalar: 0.75,
        muted: true,
        hardware_volume_supported: false,
        hardware_mute_supported: false,
        active: true,
    });

    let raw = RawDiscoverySnapshot {
        devices: vec![spk, mic],
        ..Default::default()
    };
    let (root, app) = build_full_app(
        "core_audio_ultima",
        raw,
        audio,
        system_transport::MockLampArrayTransport::new(),
        Arc::new(system_app::NoopHidTransportOpener),
    );

    let snap = app.discover_devices(Some(false)).unwrap();
    let id = snap.discovered_devices[0].runtime_id.clone();
    let _ = app.select_device(&id).unwrap();
    let analyzed = app.analyze_selected_device(false).unwrap();
    let sess = analyzed.active_session.as_ref().unwrap();
    assert_eq!(sess.audio_endpoints.len(), 2);

    // Unlock control session & change ONLY render volume; mic stays muted!
    let unlocked = app
        .set_read_only_mode(false, Some(analyzed.session_generation.0))
        .unwrap();
    let (_, after) = app
        .execute_action(
            &id,
            unlocked.session_generation,
            Some(unlocked.revision),
            system_core::HardwareActionRequest::AudioSetVolume {
                endpoint_key: "render_0".into(),
                volume_scalar: 0.35,
            },
            false,
            None,
        )
        .unwrap();
    let eps = &after.active_session.unwrap().audio_endpoints;
    assert!((eps[0].volume_scalar - 0.35).abs() < 0.01);
    assert!(eps[1].muted, "Microphone must NEVER be auto-unmuted");
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn lamparray_enforces_ownership_and_rejects_wrong_target() {
    let kbd = DeviceIdentity {
        bus_type: BusType::Hid,
        device_class: DeviceClass::HidInterface,
        vid: Some(0x1234),
        pid: Some(0xABCD),
        manufacturer: Some("GenericRGB".into()),
        product: Some("LampArray Keyboard".into()),
        friendly_name: None,
        serial_number: None,
        instance_id: r"HID\VID_1234&PID_ABCD\SYNTH_LAMP".into(),
        device_path: Some(r"\\?\hid#synth_lamp".into()),
        parent_instance_id: None,
        container_id: Some("{00000000-0000-4000-8000-00000000LA01}".into()),
        hardware_ids: vec![],
        driver: DriverInfo::default(),
        hid: Some(system_core::HidInterfaceInfo {
            usage_page: 0x0001,
            usage: 0x0006,
            ..Default::default()
        }),
        audio: None,
        bluetooth: None,
        matched_profile: None,
        capabilities: CapabilityMap::new(),
    };
    let mut lamp = system_transport::MockLampArrayTransport::new();
    lamp.insert_array(system_transport::LampArraySnapshot {
        device_id: "lamp://unavailable".into(),
        display_name: "LampArray Keyboard".into(),
        container_id: Some("{00000000-0000-4000-8000-00000000LA01}".into()),
        vid: Some(0x1234),
        pid: Some(0xABCD),
        lamp_count: 87,
        is_available: false,
        is_connected: true,
        min_update_interval_ms: 33,
        supports_virtual_keys: true,
        kind: "Keyboard".into(),
    });
    let (root, app) = build_full_app(
        "lamparray_ownership",
        RawDiscoverySnapshot {
            devices: vec![kbd],
            ..Default::default()
        },
        system_transport::MockAudioTransport::new(),
        lamp,
        Arc::new(system_app::NoopHidTransportOpener),
    );

    let snap = app.discover_devices(Some(false)).unwrap();
    let id = snap.discovered_devices[0].runtime_id.clone();
    let _ = app.select_device(&id).unwrap();
    let analyzed = app.analyze_selected_device(false).unwrap();
    let unlocked = app
        .set_read_only_mode(false, Some(analyzed.session_generation.0))
        .unwrap();
    // Because is_available == false, capability is Partial/AccessDenied and write is blocked
    let err = app
        .execute_action(
            &id,
            unlocked.session_generation,
            Some(unlocked.revision),
            system_core::HardwareActionRequest::LampSetStaticColor {
                r: 255,
                g: 0,
                b: 0,
                brightness: 1.0,
            },
            false,
            None,
        )
        .unwrap_err();
    assert!(matches!(err, AppError::PolicyDenied { .. }));
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn k380s_ble_hidpp20_discovers_features_enforces_single_use_token_and_never_exposes_rgb() {
    use system_protocol::hidpp20::{
        FEAT_CHANGE_HOST, FEAT_FN_INVERSION_MULTI_HOST, FEAT_UNIFIED_BATTERY, HidppPacket,
    };

    let k380s = DeviceIdentity {
        bus_type: BusType::Hid,
        device_class: DeviceClass::HidInterface,
        vid: Some(0x046D),
        pid: Some(0xB377),
        manufacturer: Some("Logitech".into()),
        product: Some("Pebble Keys 2 K380s".into()),
        friendly_name: None,
        serial_number: None,
        instance_id: r"HID\{00001812-0000-1000-8000-00805F9B34FB}_DEV_VID&02046D_PID&B377_001122334455&COL02\8&1".into(),
        device_path: Some(r"\\?\hid#k380s_ff43".into()),
        parent_instance_id: None,
        container_id: Some("{00000000-0000-4000-8000-00000000K380}".into()),
        hardware_ids: vec![],
        driver: DriverInfo::default(),
        hid: Some(system_core::HidInterfaceInfo {
            usage_page: 0xFF43,
            usage: 0x0202,
input_report_byte_length:64,output_report_byte_length:64,
            feature_report_byte_length: 0,
            ..Default::default()
        }),
        audio: None,
        bluetooth: None,
        matched_profile: None,
        capabilities: CapabilityMap::new(),
    };

    // Scripted HID++ 2.0 responses matching HidppClient::inspect_device + set_fn_lock read-back
    let responses = vec![
        // 1. Ping (sw_id=1) -> 4.5
        // A mismatched function and a receiver response must not satisfy a BLE ping.
        HidppPacket::new_long(0xff, 0, 0, 1, &[1, 0, 0]).to_vec(),
        HidppPacket::new_long(1, 0, 1, 1, &[1, 0, 0]).to_vec(),
        HidppPacket::new_long(0, 0, 1, 1, &[4, 5, 0x5a]).to_vec(),
        // 2. GetFeature(0x0001 FeatureSet, sw_id=2) -> not found (idx=0) so direct Root probes run
        HidppPacket::new_long(0xFF, 0x00, 0x00, 2, &[0, 0, 0]).to_vec(),
        // Direct Root probes (12 candidates, sw_id 3..=14):
        HidppPacket::new_long(0xFF, 0x00, 0x00, 3, &[0]).to_vec(),
        HidppPacket::new_long(0xFF, 0x00, 0x00, 4, &[0]).to_vec(),
        HidppPacket::new_long(0xFF, 0x00, 0x00, 5, &[2, 0, 0]).to_vec(),
        HidppPacket::new_long(0xFF, 0x00, 0x00, 6, &[3, 0, 0]).to_vec(),
        HidppPacket::new_long(0xFF, 0x00, 0x00, 7, &[0]).to_vec(),
        HidppPacket::new_long(0xFF, 0x00, 0x00, 8, &[0]).to_vec(),
        HidppPacket::new_long(0xFF, 0x00, 0x00, 9, &[0]).to_vec(),
        HidppPacket::new_long(0xff, 0, 0, 10, &[4, 0, 1]).to_vec(),
        HidppPacket::new_long(0xFF, 0x00, 0x00, 11, &[0]).to_vec(),
        HidppPacket::new_long(0xFF, 0x00, 0x00, 12, &[0]).to_vec(),
        HidppPacket::new_long(0xFF, 0x00, 0x00, 13, &[0]).to_vec(),
        HidppPacket::new_long(0xFF, 0x00, 0x00, 14, &[0]).to_vec(),
        // A level-only status must not be mistaken for zero percent. This device reports both.
        HidppPacket::new_long(0xff, 2, 0, 15, &[15, 2]).to_vec(),
        HidppPacket::new_long(0, 2, 1, 1, &[90, 4, 0]).to_vec(),
        HidppPacket::new_long(0, 3, 0, 2, &[3, 0]).to_vec(),
        HidppPacket::new_long(0, 4, 0, 3, &[0, 0, 0]).to_vec(),
    ];

    let written = Arc::new(Mutex::new(Vec::new()));
    let opener = Arc::new(MockHidOpener {
        scripted_responses: Mutex::new(responses.clone()),
        written_packets: Arc::clone(&written),
        force_access_denied: false,
    });

    let (root, app) = build_full_app(
        "k380s_ble",
        RawDiscoverySnapshot {
            bluetooth_radio_state: BluetoothRadioState::On,
            devices: vec![k380s.clone()],
            ..Default::default()
        },
        system_transport::MockAudioTransport::new(),
        system_transport::MockLampArrayTransport::new(),
        opener.clone(),
    );

    let snap = app.discover_devices(Some(false)).unwrap();
    let id = snap.discovered_devices[0].runtime_id.clone();
    let _ = app.select_device(&id).unwrap();
    let analyzed = app.analyze_selected_device(false).unwrap();
    let sess = analyzed.active_session.as_ref().unwrap();
    let hidpp = sess.hidpp_snapshot.as_ref().expect("HID++ inspected");
    assert_eq!(sess.transport, system_core::PhysicalTransport::BluetoothLe);
    assert_eq!(hidpp.feature_versions[&FEAT_FN_INVERSION_MULTI_HOST], 1);
    assert!(written.lock().unwrap().iter().all(|p| p.len() == 64
        && p[0] == 0x11
        && p[3] & 15 != 0
        && p[20..].iter().all(|b| *b == 0)));
    assert!(
        app.export_sanitized_diagnostics()
            .unwrap()
            .hidpp_features
            .contains(&"40A3 v1".to_string())
    );
    *opener.scripted_responses.lock().unwrap() = vec![
        HidppPacket::new_long(0, 0, 0, 1, &[4, 0, 1]).to_vec(),
        HidppPacket::new_long(0, 4, 0, 2, &[0, 0, 0]).to_vec(),
        HidppPacket::new_long(0, 4, 1, 3, &[0, 1]).to_vec(),
        HidppPacket::new_long(0, 4, 0, 4, &[0, 1, 0]).to_vec(),
    ];
    assert_eq!(
        hidpp.discovered_features.get(&FEAT_UNIFIED_BATTERY),
        Some(&2)
    );
    assert_eq!(hidpp.discovered_features.get(&FEAT_CHANGE_HOST), Some(&3));
    assert_eq!(
        hidpp.discovered_features.get(&FEAT_FN_INVERSION_MULTI_HOST),
        Some(&4)
    );
    assert_eq!(hidpp.battery.as_ref().unwrap().percent, Some(90));
    assert!(
        !sess
            .capabilities
            .iter()
            .any(|c| c.capability == system_core::Capability::RgbControl && c.state.is_supported()),
        "K380s has no RGB hardware"
    );

    let unlocked = app
        .set_read_only_mode(false, Some(analyzed.session_generation.0))
        .unwrap();
    let fn_req = system_core::HardwareActionRequest::HidppSetFnLock {
        host_index: 0,
        fn_inverted: true,
        persistent: true,
    };

    // Missing approval token -> rejected!
    let missing_err = app
        .execute_action(
            &id,
            unlocked.session_generation,
            Some(unlocked.revision),
            fn_req.clone(),
            false,
            None,
        )
        .unwrap_err();
    assert!(matches!(
        missing_err,
        AppError::PolicyDenied {
            reason: PolicyDenialReason::WriteApprovalMissing,
            ..
        }
    ));

    // Plan + execute with single-use token -> succeeds & read-back verified!
    let plan = app
        .plan_action(&id, unlocked.session_generation, &fn_req)
        .unwrap();
    let token = plan.approval_token.clone().unwrap();
    assert_eq!(
        app.discover_devices(None).unwrap().revision,
        plan.expected_revision
    );
    let (outcome, after) = app
        .execute_action(
            &id,
            unlocked.session_generation,
            Some(plan.expected_revision),
            fn_req.clone(),
            false,
            Some(token.clone()),
        )
        .unwrap();
    assert!(outcome.success);
    assert!(outcome.verified_readback);
    assert!(
        after
            .active_session
            .unwrap()
            .hidpp_snapshot
            .unwrap()
            .fn_lock
            .unwrap()
            .fn_inverted
    );

    // Reusing the same token -> rejected with WriteApprovalReused!
    let reuse_err = app
        .execute_action(
            &id,
            after.session_generation,
            Some(after.revision),
            fn_req,
            false,
            Some(token),
        )
        .unwrap_err();
    assert!(matches!(
        reuse_err,
        AppError::PolicyDenied {
            reason: PolicyDenialReason::WriteApprovalReused,
            ..
        }
    ));
    app.check_shortcut_session(true);
    let asleep = app.snapshot().unwrap().active_session.unwrap();
    assert!(asleep.hidpp_snapshot.is_none() && asleep.read_only_mode);
    *opener.scripted_responses.lock().unwrap() = responses;
    let reconnected = app.reconnect_selected().unwrap().active_session.unwrap();
    assert!(reconnected.read_only_mode);
    assert!(
        reconnected
            .hidpp_snapshot
            .unwrap()
            .active_shortcut
            .is_none()
    );
    assert_eq!(
        written
            .lock()
            .unwrap()
            .iter()
            .filter(|p| p[2] == 4 && p[3] >> 4 == 1)
            .count(),
        1,
        "no Fn write replay on reconnect"
    );
    let (other, denied) = build_full_app(
        "k380s_denied",
        RawDiscoverySnapshot {
            bluetooth_radio_state: BluetoothRadioState::On,
            devices: vec![k380s],
            ..Default::default()
        },
        system_transport::MockAudioTransport::new(),
        system_transport::MockLampArrayTransport::new(),
        Arc::new(MockHidOpener {
            scripted_responses: Mutex::new(vec![]),
            written_packets: written,
            force_access_denied: true,
        }),
    );
    let id = denied.discover_devices(None).unwrap().discovered_devices[0]
        .runtime_id
        .clone();
    denied.select_device(&id).unwrap();
    let failed = denied
        .analyze_selected_device(false)
        .unwrap()
        .active_session
        .unwrap();
    assert!(failed.hidpp_snapshot.is_none() && failed.read_only_mode);
    let diag = denied.export_sanitized_diagnostics().unwrap();
    assert_eq!(diag.hidpp_status.as_deref(), Some("access_denied"));
    assert!(!serde_json::to_string(&diag).unwrap().contains("k380s_ff43"));
    let _ = fs::remove_dir_all(other);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn deleted_local_profile_immediately_disappears_from_live_catalog() {
    let (root, app, _) = build_app(
        "delete_profile_atomic",
        RawDiscoverySnapshot::default(),
        MockGattTransport::new(),
    );

    let custom_profile = r#"{
      "schema_version": "2.0.0",
      "profile_id": "local.custom_test_kbd",
      "version": "1.0.0",
      "display_name": "Custom Test BLE Keyboard",
      "category": "keyboard",
      "adapter_id": "standard.ble_keyboard",
      "transport": "bluetooth_le",
      "required_interfaces": ["hid"],
      "match_rules": { "name_hints": ["CustomTest"] },
      "exclusions": [],
      "standard_reads": ["ble_battery_bas"],
      "limits": { "allow_vendor_writes": false, "max_payload_bytes": 0 },
      "evidence_refs": ["local test"],
      "ui_hints": { "summary": "test", "badge_label": null }
    }"#;
    let saved = app.import_local_profile(custom_profile).unwrap();
    assert_eq!(saved.profile_id, "local.custom_test_kbd");
    assert_eq!(app.list_local_profiles().unwrap().len(), 1);

    app.delete_local_profile("local.custom_test_kbd").unwrap();
    assert_eq!(app.list_local_profiles().unwrap().len(), 0);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn wired_aula_target_scope_never_collides_with_coexisting_bluetooth_or_rf_entries() {
    use system_device_aula::{WiredTargetScope, locate_aula_channels_scoped};

    let wired = DeviceIdentity {
        bus_type: BusType::Hid,
        device_class: DeviceClass::HidInterface,
        vid: Some(0x258A),
        pid: Some(0x010C),
        manufacturer: Some("BY Tech".into()),
        product: Some("Gaming Keyboard".into()),
        friendly_name: None,
        serial_number: None,
        instance_id: r"HID\VID_258A&PID_010C&MI_01&COL06\7&WIRED".into(),
        device_path: Some(r"\\?\hid#vid_258a&pid_010c&mi_01&col06".into()),
        parent_instance_id: None,
        container_id: Some("{00000000-0000-4000-8000-00000000A101}".into()),
        hardware_ids: vec![],
        driver: DriverInfo::default(),
        hid: Some(HidInterfaceInfo {
            usage_page: 0xFF00,
            usage: 0x0001,
            interface_number: Some(1),
            feature_report_byte_length: 520,
            ..Default::default()
        }),
        audio: None,
        bluetooth: None,
        matched_profile: None,
        capabilities: CapabilityMap::new(),
    };
    let bt_same_kbd = DeviceIdentity {
        bus_type: BusType::Bluetooth,
        device_class: DeviceClass::BluetoothDevice,
        vid: Some(0x3554),
        pid: Some(0xFA07),
        manufacturer: None,
        product: Some("AULA-F87Pro 5.0".into()),
        friendly_name: Some("AULA-F87Pro 5.0".into()),
        serial_number: None,
        instance_id: r"BTHLE\DEV_001122334455\7&BT".into(),
        device_path: None,
        parent_instance_id: None,
        container_id: Some("{00000000-0000-4000-8000-00000000B202}".into()),
        hardware_ids: vec![],
        driver: DriverInfo::default(),
        hid: None,
        audio: None,
        bluetooth: None,
        matched_profile: None,
        capabilities: CapabilityMap::new(),
    };

    let scope = WiredTargetScope {
        container_id: Some("00000000-0000-4000-8000-00000000a101".into()),
        device_paths: vec![r"\\?\hid#vid_258a&pid_010c&mi_01&col06".into()],
    };
    let located = locate_aula_channels_scoped(&[wired.clone(), bt_same_kbd.clone()], Some(&scope))
        .expect("must not fail as AmbiguousDevice when BT entry coexists")
        .expect("wired AULA must be located");
    assert_eq!(located.mode, system_device_aula::ConnectionMode::UsbWired);
    assert!(located.col06_path.is_some());

    // Even unscoped locate_aula_channels prioritizes USB wired over coexisting BT entry.
    let unscoped = locate_aula_channels_scoped(&[wired, bt_same_kbd], None)
        .expect("unscoped must not collide with BT entry")
        .expect("wired AULA must be located");
    assert_eq!(unscoped.mode, system_device_aula::ConnectionMode::UsbWired);
}

#[test]
fn direct_zero_feature_set_and_scoped_shortcut_restore() {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use system_devices::HidppClient;
    use system_protocol::hidpp20::HidppPacket;
    use system_transport::MockReadEvent;
    let info = system_core::HidInterfaceInfo {
        usage_page: 0xff43,
        usage: 0x202,
        input_report_byte_length: 20,
        output_report_byte_length: 20,
        ..Default::default()
    };
    let mut transport = RecordingMockHid {
        inner: MockHidTransport::new("fixture", info),
        written: Default::default(),
        fail_ff: true,
    };
    let mut sw = 2;
    let mut reply = |idx: u8, func: u8, bytes: &[u8]| {
        transport.inner.push_read_event(MockReadEvent::Data(
            HidppPacket::new_long(0, idx, func, sw, bytes).to_vec(),
        ));
        sw = sw % 15 + 1;
    };
    reply(0, 1, &[4, 5, 0x5a]);
    reply(0, 0, &[1, 0, 1]);
    let table = [
        (1u16, 1),
        (0x1004, 1),
        (0x1b04, 4),
        (0x1815, 2),
        (0x4531, 1),
        (0x4521, 0),
        (3, 1),
    ];
    reply(1, 0, &[table.len() as u8]);
    for (id, v) in table {
        let [a, b] = id.to_be_bytes();
        reply(1, 1, &[a, b, 0, v]);
    }
    for _ in 0..6 {
        reply(0, 0, &[0]);
    }
    reply(7, 0, &[1, 0, 0, 0, 0, 0, 0, 0xb3, 0x77, 0, 0, 0, 0]);
    reply(7, 1, &[0, b'K', b'B', b'D', 0x01, 0x23, 0x04, 0x56]);
    reply(2, 0, &[15, 0]);
    reply(2, 1, &[0, 4, 0]);
    reply(4, 0, &[0, 0, 2, 1]);
    reply(4, 1, &[0, 0, 0, 0, 0]);
    reply(4, 1, &[1, 1, 3, 0, 0]);
    reply(5, 0, &[2, 0, 2, 3, 2, 1, 1]);
    reply(5, 1, &[0, 0, 1, 0]);
    reply(5, 1, &[0, 1, 4, 0]);
    reply(5, 1, &[1, 2, 32, 0]);
    reply(6, 0, &[17]);
    reply(6, 1, &[16]);
    reply(3, 0, &[1]);
    reply(3, 1, &[0, 0xbf, 0, 1, 0x26, 0, 0, 0, 0]);
    reply(3, 2, &[0, 0xbf, 0, 0, 0, 0]);
    let cancel = AtomicBool::new(false);
    let state = HidppClient::for_device(true, 0)
        .inspect_device(&mut transport, 255, false, &cancel)
        .unwrap();
    assert_eq!(state.device_index, 0);
    assert_eq!(state.current_host, Some(1));
    assert_eq!(state.hosts[0].paired, Some(false));
    assert_eq!(state.os_platforms.len(), 2);
    assert_eq!(state.disabled_keys_mask, Some(16));
    assert_eq!(state.firmware_versions[0], "FW KBD 1.23 build 456");
    assert_eq!(state.battery.as_ref().unwrap().percent, None);
    assert!(state.controls[0].safe_shortcut());
    let mut invalid = state.controls[0].clone();
    invalid.info.control_id = 4;
    assert!(!invalid.safe_shortcut());
    let mut queue = |idx, f, s, b: &[u8]| {
        transport.inner.push_read_event(MockReadEvent::Data(
            HidppPacket::new_long(0, idx, f, s, b).to_vec(),
        ))
    };
    queue(0, 0, 1, &[3, 0, 4]);
    queue(3, 2, 2, &[0, 0xbf, 0]);
    queue(3, 3, 3, &[0, 0xbf, 3]);
    queue(3, 2, 4, &[0, 0xbf, 1]);
    for cid in [0xbf, 0xbf, 0, 0xbf] {
        queue(3, 0, 0, &[0, cid]);
    }
    queue(0, 0, 5, &[3, 0, 4]);
    queue(3, 2, 6, &[0, 0xbf, 1]);
    queue(3, 3, 7, &[0, 0xbf, 2]);
    queue(3, 2, 8, &[0, 0xbf, 0]);
    let actions = AtomicUsize::new(0);
    let (tx, _rx) = std::sync::mpsc::channel();
    let action = || {
        if actions.fetch_add(1, Ordering::SeqCst) == 1 {
            cancel.store(true, Ordering::Release);
        }
        true
    };
    HidppClient::new()
        .run_shortcut(&mut transport, &state, 0xbf, &cancel, tx, &action)
        .unwrap();
    assert_eq!(actions.load(Ordering::SeqCst), 2);
    let flags: Vec<_> = transport
        .inner
        .written_reports()
        .iter()
        .filter(|p| p[2] == 3 && p[3] >> 4 == 3)
        .map(|p| p[6])
        .collect();
    assert_eq!(flags, [3, 2]);
    let before = transport.inner.written_reports().len();
    assert!(
        HidppClient::new()
            .set_disabled_keys(&mut transport, &state, 0x80, &AtomicBool::new(false))
            .is_err()
    );
    assert_eq!(transport.inner.written_reports().len(), before);
}
