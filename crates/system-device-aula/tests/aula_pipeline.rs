use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::sync::{Arc, Mutex};
use system_core::traits::RawDescriptor;
use system_core::{
    BusType, Capability, CapabilityMap, CapabilityState, DataProvenance, DeviceClass,
    DeviceIdentity, DriverInfo, HidInterfaceInfo, HidTransport, SystemCoreError,
};
use system_device_aula::protocol::{
    MACRO_CHUNK_COUNT, build_macro_chunk_request, build_read_request, led_signature_ok,
    matrix_signature_ok, parse_feature_response, parse_macro_table, rgb_signature_ok,
};
use system_device_aula::{
    AllowedOpcode, AulaCapabilityId, AulaCommand, AulaError, AulaModelVariant, AulaResult,
    AulaService, CommandRequest, ConnectionMode, ConnectionState, DiscoveryBackend, EvidenceTier,
    F87PRO_ALT_IDENTITY_FINGERPRINT, F87PRO_IDENTITY_FINGERPRINT, HardwareBackupRecord,
    HardwareIdentityStatus, KeyAction, KeyBinding, KeyLayer, KeymapConfig, LED_BLOCK_LEN,
    LightingConfig, LightingDirection, LightingEffect, MACRO_TABLE_LEN, MATRIX_LAYER_LEN,
    MacroDefinition, MacroRepeatMode, MacroStep, PER_KEY_BLOCK_LEN, PER_KEY_COMPACT_LEN,
    PER_KEY_PLANE_LEN, PerKeyColorEntry, PowerConfig, ProfileStore, RGB_PALETTE_LEN,
    ReactiveStreamMode, RgbColor, SideLightConfig, SideLightMode, StateOrigin, TransportFactory,
    UsbDeviceMetadata, VerificationPolicy, WIRED_LIVE_HEADER, WindowsDiscoveryBackend,
    WindowsTransportFactory, locate_aula_channels, parse_led_block,
};
use system_protocol::{format_hex, parse_hex_bytes, parse_hid_report_descriptor};
use system_transport::MockHidTransport;

struct FakeDiscovery {
    devices: Mutex<Vec<DeviceIdentity>>,
    metadata: UsbDeviceMetadata,
}

impl DiscoveryBackend for FakeDiscovery {
    fn discover_devices(&self) -> AulaResult<Vec<DeviceIdentity>> {
        Ok(self.devices.lock().unwrap().clone())
    }

    fn query_usb_polling_interval_ms(&self, _vid: u16, _pid: u16) -> Option<u8> {
        self.metadata.polling_interval_ms
    }

    fn query_usb_metadata(&self, _vid: u16, _pid: u16) -> UsbDeviceMetadata {
        self.metadata.clone()
    }
}

struct MockFactory {
    transports: Mutex<HashMap<String, Arc<Mutex<MockHidTransport>>>>,
}

struct SharedMockTransport(Arc<Mutex<MockHidTransport>>);

impl HidTransport for SharedMockTransport {
    fn device_path(&self) -> &str {
        "mock://aula"
    }

    fn interface_info(&self) -> &HidInterfaceInfo {
        static DEFAULT_INFO: HidInterfaceInfo = HidInterfaceInfo {
            usage_page: 0xFF00,
            usage: 0x0001,
            interface_number: Some(1),
            input_report_byte_length: 8,
            output_report_byte_length: 0,
            feature_report_byte_length: 520,
            number_input_button_caps: 0,
            number_input_value_caps: 0,
            number_output_button_caps: 0,
            number_output_value_caps: 0,
            number_feature_button_caps: 0,
            number_feature_value_caps: 0,
            descriptor_source: None,
        };
        &DEFAULT_INFO
    }

    fn read_input_timeout(
        &mut self,
        timeout: std::time::Duration,
        cancel: &std::sync::atomic::AtomicBool,
    ) -> system_core::Result<Option<Vec<u8>>> {
        self.0.lock().unwrap().read_input_timeout(timeout, cancel)
    }

    fn get_input_report(
        &mut self,
        report_id: u8,
        report_length: usize,
    ) -> system_core::Result<Vec<u8>> {
        self.0
            .lock()
            .unwrap()
            .get_input_report(report_id, report_length)
    }

    fn get_feature_report(
        &mut self,
        report_id: u8,
        report_length: usize,
    ) -> system_core::Result<Vec<u8>> {
        self.0
            .lock()
            .unwrap()
            .get_feature_report(report_id, report_length)
    }

    fn set_feature_report(&mut self, data: &[u8]) -> system_core::Result<()> {
        HidTransport::set_feature_report(&mut *self.0.lock().unwrap(), data)
    }

    fn write_output_report(&mut self, data: &[u8]) -> system_core::Result<usize> {
        self.0.lock().unwrap().write_output_report(data)
    }

    fn read_descriptor(&mut self) -> system_core::Result<system_core::traits::RawDescriptor> {
        self.0.lock().unwrap().read_descriptor()
    }
}

impl TransportFactory for MockFactory {
    fn open_read_only(
        &self,
        device_path: &str,
        _interface_number: Option<i32>,
    ) -> AulaResult<Box<dyn HidTransport>> {
        let map = self.transports.lock().unwrap();
        let t = map
            .get(device_path)
            .ok_or_else(|| AulaError::DeviceNotFound(device_path.to_string()))?;
        Ok(Box::new(SharedMockTransport(Arc::clone(t))))
    }

    fn open_read_write(
        &self,
        device_path: &str,
        _interface_number: Option<i32>,
    ) -> AulaResult<Box<dyn HidTransport>> {
        let map = self.transports.lock().unwrap();
        let t = map
            .get(device_path)
            .ok_or_else(|| AulaError::DeviceNotFound(device_path.to_string()))?;
        Ok(Box::new(SharedMockTransport(Arc::clone(t))))
    }
}

fn aula_hid_node(
    col: &str,
    mi: i32,
    in_b: u16,
    feat_b: u16,
    access: CapabilityState,
) -> DeviceIdentity {
    let mut caps = CapabilityMap::new();
    caps.set(Capability::HidFeatureReport, access);
    DeviceIdentity {
        bus_type: BusType::Hid,
        device_class: DeviceClass::HidInterface,
        vid: Some(0x258A),
        pid: Some(0x010C),
        manufacturer: Some("BY Tech".into()),
        product: Some("Gaming Keyboard".into()),
        friendly_name: None,
        serial_number: None,
        instance_id: format!(r"HID\VID_258A&PID_010C&MI_{mi:02}&{col}\0"),
        device_path: Some(format!("mock://258a_010c/mi_{mi:02}/{col}")),
        parent_instance_id: None,
        container_id: Some("{00000000-0000-4000-8000-00000000F870}".into()),
        hardware_ids: vec![],
        driver: DriverInfo::default(),
        hid: Some(HidInterfaceInfo {
            usage_page: 0xFF00,
            usage: 0x0001,
            interface_number: Some(mi),
            input_report_byte_length: in_b,
            output_report_byte_length: 0,
            feature_report_byte_length: feat_b,
            ..Default::default()
        }),
        audio: None,
        bluetooth: None,
        matched_profile: Some("aula.f87.series.candidate".into()),
        capabilities: caps,
    }
}

fn wired_test_devices() -> Vec<DeviceIdentity> {
    vec![
        // Unrelated VXE mouse sharing Compx VID 0x3554 must be ignored.
        DeviceIdentity {
            bus_type: BusType::Hid,
            device_class: DeviceClass::HidInterface,
            vid: Some(0x3554),
            pid: Some(0xF58A),
            manufacturer: None,
            product: Some("VXE NordicMouse 1K Dongle".into()),
            friendly_name: None,
            serial_number: None,
            instance_id: r"HID\VID_3554&PID_F58A&MI_01\0".into(),
            device_path: Some("mock://3554_f58a".into()),
            parent_instance_id: None,
            container_id: Some("{MOUSE-CONTAINER}".into()),
            hardware_ids: vec![],
            driver: DriverInfo::default(),
            hid: None,
            audio: None,
            bluetooth: None,
            matched_profile: None,
            capabilities: CapabilityMap::new(),
        },
        aula_hid_node("COL03", 1, 4, 0, CapabilityState::unsupported("Feature=0")),
        aula_hid_node("COL05", 1, 0, 6, CapabilityState::supported()),
        aula_hid_node("COL06", 1, 8, 520, CapabilityState::supported()),
    ]
}

#[test]
fn parses_verified_wired_240b_wire_descriptor_fixture() {
    let fixture_path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../research/devices/aula-f87/fixtures/wired_258a_010c_descriptors.json"
    );
    let json_text = fs::read_to_string(fixture_path).unwrap();
    let doc: serde_json::Value = serde_json::from_str(&json_text).unwrap();
    let if1_hex = doc["usb_interfaces"][1]["wire_hid_descriptor_hex"]
        .as_str()
        .unwrap();
    let raw = parse_hex_bytes(if1_hex).unwrap();
    assert_eq!(raw.len(), 240);

    let parsed = parse_hid_report_descriptor(&raw).unwrap();
    assert!(parsed.uses_explicit_report_ids);
    let rep_05 = parsed
        .feature_reports
        .iter()
        .find(|r| r.report_id == 0x05)
        .unwrap();
    assert_eq!(rep_05.windows_buffer_length, 6);

    let rep_06 = parsed
        .feature_reports
        .iter()
        .find(|r| r.report_id == 0x06)
        .unwrap();
    assert_eq!(rep_06.windows_buffer_length, 520);
}

#[test]
fn disambiguates_col05_col06_and_enforces_strict_readonly_policy() {
    let devices = wired_test_devices();
    let located = locate_aula_channels(&devices).unwrap().unwrap();
    assert_eq!(located.mode, ConnectionMode::UsbWired);
    assert_eq!(
        located.col05_path.as_deref(),
        Some("mock://258a_010c/mi_01/COL05")
    );
    assert_eq!(
        located.col06_path.as_deref(),
        Some("mock://258a_010c/mi_01/COL06")
    );

    let col05 = Arc::new(Mutex::new(MockHidTransport::new(
        "mock://258a_010c/mi_01/COL05",
        devices[2].hid.clone().unwrap(),
    )));
    let col06 = Arc::new(Mutex::new(MockHidTransport::new(
        "mock://258a_010c/mi_01/COL06",
        devices[3].hid.clone().unwrap(),
    )));

    let mut map = HashMap::new();
    map.insert(
        "mock://258a_010c/mi_01/COL05".to_string(),
        Arc::clone(&col05),
    );
    map.insert(
        "mock://258a_010c/mi_01/COL06".to_string(),
        Arc::clone(&col06),
    );

    let temp_root = std::env::temp_dir().join("systemcore_aula_strict_test");
    let _ = fs::remove_dir_all(&temp_root);

    let service = AulaService::with_backends(
        Arc::new(FakeDiscovery {
            devices: Mutex::new(devices),
            metadata: UsbDeviceMetadata {
                polling_interval_ms: Some(1),
                bcd_device: Some(0x0100),
                ..Default::default()
            },
        }),
        Arc::new(MockFactory {
            transports: Mutex::new(map),
        }),
        ProfileStore::with_root(&temp_root),
        VerificationPolicy::StrictHardwareVerified,
    );

    let snap = service.refresh().unwrap();
    assert_eq!(
        snap.overview.connection_state,
        ConnectionState::ConnectedReadOnly
    );
    assert_eq!(snap.overview.polling_rate_hz.value, Some(1000));
    assert_eq!(
        snap.overview.polling_rate_hz.provenance,
        DataProvenance::Estimated
    );
    assert!(!snap.overview.polling_rate_hz.is_measured());
    assert!(snap.overview.battery_percent.value.is_none());

    for sw_id in [
        AulaCapabilityId::LocalProfiles,
        AulaCapabilityId::ConfigImportExport,
        AulaCapabilityId::DiagnosticsExport,
    ] {
        let entry = snap.capabilities.iter().find(|c| c.id == sw_id).unwrap();
        assert_eq!(entry.evidence_tier, EvidenceTier::SoftwareCapability);
    }

    let hw_id = snap
        .capabilities
        .iter()
        .find(|c| c.id == AulaCapabilityId::HardwareIdentity)
        .unwrap();
    assert!(matches!(hw_id.state, CapabilityState::Unknown { .. }));

    // Under StrictHardwareVerified, unverified lighting write MUST fail with zero bytes written.
    let err = service
        .execute(CommandRequest {
            command: AulaCommand::PreviewLighting(LightingConfig::default()),
            dry_run: false,
            confirm_persistent_write: false,
        })
        .unwrap_err();
    assert!(matches!(err, AulaError::CapabilityNotVerified { .. }));
    assert!(col06.lock().unwrap().written_feature_reports().is_empty());

    let _ = fs::remove_dir_all(&temp_root);
}

struct FakeF87ProState {
    info: HidInterfaceInfo,
    identity: [u8; 6],
    led: [u8; LED_BLOCK_LEN],
    rgb: [u8; RGB_PALETTE_LEN],
    per_key: [u8; PER_KEY_BLOCK_LEN],
    layers: [[u8; MATRIX_LAYER_LEN]; 4],
    macros: [u8; MACRO_TABLE_LEN],
    last_response: Vec<u8>,
    write_count: usize,
    realtime_frames_sent: usize,
    next_write_error: Option<SystemCoreError>,
}

impl FakeF87ProState {
    fn new(info: HidInterfaceInfo) -> Self {
        let mut led = [0u8; LED_BLOCK_LEN];
        led[0x03] = 1; // debounce stage 2
        led[0x0A] = 11; // NeonStream
        led[0x12] = 1; // Side Flow
        led[0x13] = 6; // White
        led[0x14] = 3; // Brightness 3
        led[0x15] = 2; // Speed 2
        led[0x18] = 10; // 5 min sleep
        led[0x3A + 2 * 10] = 3;
        led[0x3B + 2 * 10] = (2 << 4) | 7;
        led[0x7E] = 0x5A;
        led[0x7F] = 0xA5;

        let mut rgb = [0u8; RGB_PALETTE_LEN];
        rgb[0x1FA] = 0x5A;
        rgb[0x1FB] = 0xA5;
        for seg in 1..=13 {
            let off = seg * 21;
            rgb[off..off + 3].copy_from_slice(&[255, 0, 0]);
        }

        let mut per_key = [0u8; PER_KEY_BLOCK_LEN];
        per_key[378..384].copy_from_slice(&[0x11, 0x22, 0x33, 0x44, 0x55, 0x66]);

        let mut layers = [[0u8; MATRIX_LAYER_LEN]; 4];
        for layer in &mut layers {
            layer[508..512].copy_from_slice(&[0x00, 0x00, 0x5A, 0xA5]);
            layer[59 * 4..59 * 4 + 4].copy_from_slice(&[0x0D, 0x00, 0x00, 0x00]);
        }
        layers[0][9 * 4..9 * 4 + 4].copy_from_slice(&[0x00, 0x00, 0x00, 0x04]); // 'a' default

        Self {
            info,
            identity: F87PRO_IDENTITY_FINGERPRINT,
            led,
            rgb,
            per_key,
            layers,
            macros: [0u8; MACRO_TABLE_LEN],
            last_response: vec![0u8; 520],
            write_count: 0,
            realtime_frames_sent: 0,
            next_write_error: None,
        }
    }

    fn handle_set_feature(&mut self, data: &[u8]) -> system_core::Result<()> {
        if let Some(err) = self.next_write_error.take() {
            return Err(err);
        }
        if data.len() != 520 || data[0] != 0x06 {
            return Err(SystemCoreError::InvalidArgument(
                "Expected 520B Report ID 0x06".into(),
            ));
        }
        let cmd = data[1];
        let sub = data[2];
        let chunk_idx = usize::from(data[5]);
        let req_len = usize::from(u16::from_le_bytes([data[6], data[7]]));
        let mut resp = vec![0u8; 520];
        resp[..8].copy_from_slice(&data[..8]);

        match cmd {
            0x82 => {
                resp[8..14].copy_from_slice(&self.identity);
                self.last_response = resp;
            }
            0x84 => {
                resp[8..8 + LED_BLOCK_LEN].copy_from_slice(&self.led);
                self.last_response = resp;
            }
            0x04 => {
                self.led.copy_from_slice(&data[8..8 + LED_BLOCK_LEN]);
                self.write_count += 1;
            }
            0x8A => {
                resp[8..520].copy_from_slice(&self.rgb);
                self.last_response = resp;
            }
            0x0A => {
                self.rgb.copy_from_slice(&data[8..520]);
                self.write_count += 1;
            }
            0x86 => {
                if req_len != PER_KEY_BLOCK_LEN && req_len != PER_KEY_COMPACT_LEN {
                    return Err(SystemCoreError::ProtocolError(format!(
                        "Unexpected 0x86 length {req_len}"
                    )));
                }
                resp[8..8 + req_len].copy_from_slice(&self.per_key[..req_len]);
                self.last_response = resp;
            }
            0x06 => {
                if req_len != PER_KEY_BLOCK_LEN && req_len != PER_KEY_COMPACT_LEN {
                    return Err(SystemCoreError::ProtocolError(format!(
                        "Unexpected 0x06 length {req_len}"
                    )));
                }
                self.per_key[..req_len].copy_from_slice(&data[8..8 + req_len]);
                self.write_count += 1;
            }
            0x08 => {
                if data[..8] != WIRED_LIVE_HEADER {
                    return Err(SystemCoreError::ProtocolError(
                        "Invalid volatile 0x08 live RGB header".into(),
                    ));
                }
                self.realtime_frames_sent += 1;
            }
            0x83 => {
                let l = usize::from(sub);
                resp[8..520].copy_from_slice(&self.layers[l]);
                self.last_response = resp;
            }
            0x03 => {
                let l = usize::from(sub);
                self.layers[l].copy_from_slice(&data[8..520]);
                self.write_count += 1;
            }
            0x85 => {
                let start = chunk_idx * 512;
                resp[8..520].copy_from_slice(&self.macros[start..start + 512]);
                self.last_response = resp;
            }
            0x05 => {
                let start = chunk_idx * 512;
                self.macros[start..start + 512].copy_from_slice(&data[8..520]);
                self.write_count += 1;
            }
            other => {
                return Err(SystemCoreError::ProtocolError(format!(
                    "Unexpected command 0x{other:02X}"
                )));
            }
        }
        Ok(())
    }
}

struct FakeF87ProTransport {
    state: Arc<Mutex<FakeF87ProState>>,
    info: HidInterfaceInfo,
}

impl HidTransport for FakeF87ProTransport {
    fn device_path(&self) -> &str {
        "mock://258a_010c/mi_01/COL06"
    }

    fn interface_info(&self) -> &HidInterfaceInfo {
        &self.info
    }

    fn read_input_timeout(
        &mut self,
        _timeout: std::time::Duration,
        _cancel: &std::sync::atomic::AtomicBool,
    ) -> system_core::Result<Option<Vec<u8>>> {
        Ok(None)
    }

    fn get_input_report(
        &mut self,
        _report_id: u8,
        _report_length: usize,
    ) -> system_core::Result<Vec<u8>> {
        Err(SystemCoreError::UnsupportedCapability {
            capability: "get_input_report".into(),
            reason: "Unused".into(),
        })
    }

    fn get_feature_report(
        &mut self,
        _report_id: u8,
        _report_length: usize,
    ) -> system_core::Result<Vec<u8>> {
        Ok(self.state.lock().unwrap().last_response.clone())
    }

    fn set_feature_report(&mut self, data: &[u8]) -> system_core::Result<()> {
        self.state.lock().unwrap().handle_set_feature(data)
    }

    fn write_output_report(&mut self, _data: &[u8]) -> system_core::Result<usize> {
        Ok(0)
    }

    fn read_descriptor(&mut self) -> system_core::Result<RawDescriptor> {
        Err(SystemCoreError::UnsupportedCapability {
            capability: "read_descriptor".into(),
            reason: "Unused".into(),
        })
    }
}

struct FakeF87ProFactory(Arc<Mutex<FakeF87ProState>>);

impl TransportFactory for FakeF87ProFactory {
    fn open_read_only(
        &self,
        _device_path: &str,
        _interface_number: Option<i32>,
    ) -> AulaResult<Box<dyn HidTransport>> {
        let info = self.0.lock().unwrap().info.clone();
        Ok(Box::new(FakeF87ProTransport {
            state: Arc::clone(&self.0),
            info,
        }))
    }

    fn open_read_write(
        &self,
        _device_path: &str,
        _interface_number: Option<i32>,
    ) -> AulaResult<Box<dyn HidTransport>> {
        let info = self.0.lock().unwrap().info.clone();
        Ok(Box::new(FakeF87ProTransport {
            state: Arc::clone(&self.0),
            info,
        }))
    }
}

#[test]
fn f87pro_rmw_pipeline_verifies_identity_writes_readback_backup_and_disconnect() {
    let devices = wired_test_devices();
    let col06_info = devices[3].hid.clone().unwrap();
    let hw_state = Arc::new(Mutex::new(FakeF87ProState::new(col06_info)));

    let temp_root = std::env::temp_dir().join("systemcore_aula_f87pro_rmw_test");
    let _ = fs::remove_dir_all(&temp_root);

    let service = AulaService::with_backends(
        Arc::new(FakeDiscovery {
            devices: Mutex::new(devices),
            metadata: UsbDeviceMetadata {
                polling_interval_ms: Some(1),
                bcd_device: Some(0x0100),
                ..Default::default()
            },
        }),
        Arc::new(FakeF87ProFactory(Arc::clone(&hw_state))),
        ProfileStore::with_root(&temp_root),
        VerificationPolicy::StrictHardwareVerified,
    )
    .with_io_delays(false);
    service.refresh().unwrap();

    // 1. Before 0x82 verification, StrictHardwareVerified MUST block writes with zero hardware writes.
    assert!(matches!(
        service
            .execute(CommandRequest {
                command: AulaCommand::CommitLighting(LightingConfig::default()),
                dry_run: false,
                confirm_persistent_write: true,
            })
            .unwrap_err(),
        AulaError::CapabilityNotVerified { .. }
    ));
    assert_eq!(hw_state.lock().unwrap().write_count, 0);

    // 2. ReadHardwareState works in read-only mode, verifies F87Pro 0x82 fingerprint, hydrates
    // profile, saves initial backup, and unlocks ALL 12 live-verified write/backup/reactive caps.
    let read_out = service
        .execute(CommandRequest {
            command: AulaCommand::ReadHardwareState,
            dry_run: false,
            confirm_persistent_write: false,
        })
        .unwrap();
    assert!(read_out.executed);
    assert_eq!(read_out.state_origin, StateOrigin::VerifiedHardware);

    let snap = service.snapshot().unwrap();
    assert_eq!(
        snap.overview.identity_status,
        HardwareIdentityStatus::Verified {
            variant: AulaModelVariant::F87Pro,
            firmware_version: None,
        }
    );
    assert_eq!(
        snap.active_profile.lighting.effect,
        LightingEffect::NeonStream
    );
    assert_eq!(snap.active_profile.power.debounce_ms, 2);
    assert_eq!(snap.active_profile.power.sleep_timer_minutes, 5);
    let initial_backup_id = snap.last_verified_hardware_backup_id.clone().unwrap();

    for verified_cap in [
        AulaCapabilityId::HardwareIdentity,
        AulaCapabilityId::RgbEffects,
        AulaCapabilityId::LightingParameters,
        AulaCapabilityId::PerKeyRgb,
        AulaCapabilityId::SideLighting,
        AulaCapabilityId::KeyRemapping,
        AulaCapabilityId::FnLayerRemap,
        AulaCapabilityId::Macros,
        AulaCapabilityId::DebounceConfig,
        AulaCapabilityId::SleepTimer,
        AulaCapabilityId::VerifiedHardwareBackup,
        AulaCapabilityId::MusicReactiveLighting,
        AulaCapabilityId::TelemetryReactiveLighting,
    ] {
        let entry = snap
            .capabilities
            .iter()
            .find(|c| c.id == verified_cap)
            .unwrap();
        assert!(
            entry.state.is_supported(),
            "{verified_cap:?} should be Supported after 0x82 F87Pro verification"
        );
    }
    for unsupported in [
        AulaCapabilityId::BatteryRead,
        AulaCapabilityId::FirmwareRead,
        AulaCapabilityId::HardwareProfiles,
        AulaCapabilityId::PowerManagement,
        AulaCapabilityId::PollingRateWrite,
    ] {
        let entry = snap
            .capabilities
            .iter()
            .find(|c| c.id == unsupported)
            .unwrap();
        assert!(matches!(entry.state, CapabilityState::Unsupported { .. }));
    }

    // Read-only session rejects write commands unless unlocked.
    let cfg = LightingConfig {
        effect: LightingEffect::Static,
        brightness: 4,
        speed: 2,
        direction: LightingDirection::LeftToRight,
        primary_color: RgbColor {
            r: 0,
            g: 180,
            b: 255,
        },
        rainbow_mode: false,
    };
    assert!(matches!(
        service
            .execute(CommandRequest {
                command: AulaCommand::CommitLighting(cfg.clone()),
                dry_run: false,
                confirm_persistent_write: true,
            })
            .unwrap_err(),
        AulaError::ReadOnlySession(_)
    ));

    // Dry-run validates without mutating hardware.
    let dry = service
        .execute(CommandRequest {
            command: AulaCommand::CommitLighting(cfg.clone()),
            dry_run: true,
            confirm_persistent_write: false,
        })
        .unwrap();
    assert!(dry.dry_run);
    assert_eq!(hw_state.lock().unwrap().write_count, 0);

    // 3. Unlock write mode and verify persistent confirmation + RMW lighting + deduplication.
    service.set_read_only_mode(false).unwrap();
    assert!(matches!(
        service
            .execute(CommandRequest {
                command: AulaCommand::CommitLighting(cfg.clone()),
                dry_run: false,
                confirm_persistent_write: false,
            })
            .unwrap_err(),
        AulaError::WriteAuthorizationRequired(_)
    ));

    let light_out = service
        .execute(CommandRequest {
            command: AulaCommand::CommitLighting(cfg.clone()),
            dry_run: false,
            confirm_persistent_write: true,
        })
        .unwrap();
    assert!(light_out.executed);
    assert!(!light_out.flash_write_skipped_unchanged);
    assert_eq!(hw_state.lock().unwrap().led[0x0A], 1);
    assert_eq!(&hw_state.lock().unwrap().rgb[21..24], &[0, 180, 255]);

    // Repeating identical config skips hardware write via live comparison.
    let repeat_out = service
        .execute(CommandRequest {
            command: AulaCommand::CommitLighting(cfg.clone()),
            dry_run: false,
            confirm_persistent_write: true,
        })
        .unwrap();
    assert!(repeat_out.flash_write_skipped_unchanged);

    // 4. Unsupported power management (separate LED idle timer) stays blocked under StrictHardwareVerified.
    assert!(matches!(
        service
            .execute(CommandRequest {
                command: AulaCommand::SetPowerConfig(PowerConfig::default()),
                dry_run: false,
                confirm_persistent_write: true,
            })
            .unwrap_err(),
        AulaError::UnsupportedInCurrentMode(_)
    ));

    // 5. Restore initial verified hardware backup reverts lighting.
    service
        .execute(CommandRequest {
            command: AulaCommand::RestoreVerifiedBackup {
                backup_id: initial_backup_id,
            },
            dry_run: false,
            confirm_persistent_write: true,
        })
        .unwrap();
    assert_eq!(hw_state.lock().unwrap().led[0x0A], 11);
    assert_eq!(hw_state.lock().unwrap().led[0x03], 1);
    assert_eq!(hw_state.lock().unwrap().led[0x18], 10);
    assert_eq!(&hw_state.lock().unwrap().rgb[21..24], &[255, 0, 0]);

    // 6. Simulate USB disconnect during write.
    hw_state.lock().unwrap().next_write_error =
        Some(SystemCoreError::Disconnected("Cable pulled".into()));
    let disc_err = service
        .execute(CommandRequest {
            command: AulaCommand::CommitLighting(cfg),
            dry_run: false,
            confirm_persistent_write: true,
        })
        .unwrap_err();
    assert!(matches!(disc_err, AulaError::Disconnected(_)));
    assert_eq!(
        service.snapshot().unwrap().overview.connection_state,
        ConnectionState::Disconnected
    );

    let _ = fs::remove_dir_all(&temp_root);
}

#[test]
fn mock_verified_rmw_covers_debounce_sleep_keymap_and_macros() {
    let devices = wired_test_devices();
    let col06_info = devices[3].hid.clone().unwrap();
    let hw_state = Arc::new(Mutex::new(FakeF87ProState::new(col06_info)));

    let temp_root = std::env::temp_dir().join("systemcore_aula_f87pro_mock_extra_test");
    let _ = fs::remove_dir_all(&temp_root);

    let mut verified = BTreeSet::new();
    verified.insert(AulaCapabilityId::DebounceConfig);
    verified.insert(AulaCapabilityId::SleepTimer);
    verified.insert(AulaCapabilityId::KeyRemapping);
    verified.insert(AulaCapabilityId::FnLayerRemap);
    verified.insert(AulaCapabilityId::Macros);
    verified.insert(AulaCapabilityId::SideLighting);
    verified.insert(AulaCapabilityId::PerKeyRgb);
    verified.insert(AulaCapabilityId::VerifiedHardwareBackup);
    verified.insert(AulaCapabilityId::TelemetryReactiveLighting);

    let service = AulaService::with_backends(
        Arc::new(FakeDiscovery {
            devices: Mutex::new(devices),
            metadata: UsbDeviceMetadata {
                polling_interval_ms: Some(1),
                bcd_device: Some(0x0100),
                ..Default::default()
            },
        }),
        Arc::new(FakeF87ProFactory(Arc::clone(&hw_state))),
        ProfileStore::with_root(&temp_root),
        VerificationPolicy::MockTestVerified(verified),
    )
    .with_io_delays(false);
    service.refresh().unwrap();
    service.set_read_only_mode(false).unwrap();

    service
        .execute(CommandRequest {
            command: AulaCommand::SetDebounce(4),
            dry_run: false,
            confirm_persistent_write: true,
        })
        .unwrap();
    service
        .execute(CommandRequest {
            command: AulaCommand::SetSleepTimer(10),
            dry_run: false,
            confirm_persistent_write: true,
        })
        .unwrap();
    assert_eq!(hw_state.lock().unwrap().led[0x03], 3);
    assert_eq!(hw_state.lock().unwrap().led[0x18], 20);

    service
        .execute(CommandRequest {
            command: AulaCommand::ApplyKeymap(KeymapConfig {
                bindings: vec![
                    KeyBinding {
                        key_id: "a".into(),
                        layer: KeyLayer::Base,
                        action: KeyAction::Standard { hid_usage: 0x05 },
                    },
                    KeyBinding {
                        key_id: "pause".into(),
                        layer: KeyLayer::Fn,
                        action: KeyAction::Consumer { usage_id: 0x00CD },
                    },
                ],
            }),
            dry_run: false,
            confirm_persistent_write: true,
        })
        .unwrap();
    assert_eq!(
        &hw_state.lock().unwrap().layers[0][9 * 4..9 * 4 + 4],
        &[0x00, 0x00, 0x00, 0x05]
    );
    assert_eq!(
        &hw_state.lock().unwrap().layers[1][96 * 4..96 * 4 + 4],
        &[0x02, 0x00, 0x00, 0xCD]
    );

    service
        .execute(CommandRequest {
            command: AulaCommand::ApplyMacro(MacroDefinition {
                id: "copy".into(),
                name: "Copy".into(),
                repeat_mode: MacroRepeatMode::Once,
                steps: vec![
                    MacroStep::KeyDown { hid_usage: 0x06 },
                    MacroStep::DelayMs { ms: 20 },
                    MacroStep::KeyUp { hid_usage: 0x06 },
                ],
            }),
            dry_run: false,
            confirm_persistent_write: true,
        })
        .unwrap();
    assert_ne!(hw_state.lock().unwrap().macros[0], 0);

    service
        .execute(CommandRequest {
            command: AulaCommand::SetSideLight(SideLightConfig {
                mode: SideLightMode::Static,
                brightness: 2,
                speed: 1,
                color: RgbColor { r: 255, g: 0, b: 0 },
            }),
            dry_run: false,
            confirm_persistent_write: true,
        })
        .unwrap();
    assert_eq!(&hw_state.lock().unwrap().led[0x12..=0x15], &[3, 0, 2, 1]);

    service
        .execute(CommandRequest {
            command: AulaCommand::CommitPerKey(vec![
                PerKeyColorEntry {
                    key_id: "esc".into(),
                    color: RgbColor { r: 255, g: 0, b: 0 },
                },
                PerKeyColorEntry {
                    key_id: "a".into(),
                    color: RgbColor { r: 0, g: 255, b: 0 },
                },
            ]),
            dry_run: false,
            confirm_persistent_write: true,
        })
        .unwrap();
    {
        let st = hw_state.lock().unwrap();
        assert_eq!(st.per_key[0], 255);
        assert_eq!(st.per_key[PER_KEY_PLANE_LEN + 9], 255);
        assert_eq!(&st.per_key[378..384], &[0x11, 0x22, 0x33, 0x44, 0x55, 0x66]);
        assert_eq!(st.led[0x09], 1);
        assert_eq!(st.led[0x0A], 21);
    }

    let writes_before_preview = hw_state.lock().unwrap().write_count;
    let preview_out = service
        .execute(CommandRequest {
            command: AulaCommand::PreviewPerKey(vec![PerKeyColorEntry {
                key_id: "space".into(),
                color: RgbColor { r: 0, g: 0, b: 255 },
            }]),
            dry_run: false,
            confirm_persistent_write: false,
        })
        .unwrap();
    assert!(preview_out.executed);
    {
        let st = hw_state.lock().unwrap();
        assert_eq!(st.realtime_frames_sent, 1);
        assert_eq!(st.write_count, writes_before_preview);
    }

    // Reactive CPU telemetry stream sends volatile 0x08 frames with zero flash writes and stops cleanly.
    let stream_out = service
        .execute(CommandRequest {
            command: AulaCommand::SetReactiveMode(ReactiveStreamMode::Telemetry),
            dry_run: false,
            confirm_persistent_write: false,
        })
        .unwrap();
    assert!(stream_out.executed);
    assert_eq!(
        service.snapshot().unwrap().reactive_mode,
        ReactiveStreamMode::Telemetry
    );
    std::thread::sleep(std::time::Duration::from_millis(25));
    service
        .execute(CommandRequest {
            command: AulaCommand::SetReactiveMode(ReactiveStreamMode::Off),
            dry_run: false,
            confirm_persistent_write: false,
        })
        .unwrap();
    assert_eq!(
        service.snapshot().unwrap().reactive_mode,
        ReactiveStreamMode::Off
    );
    {
        let st = hw_state.lock().unwrap();
        assert!(st.realtime_frames_sent >= 2);
        assert_eq!(st.write_count, writes_before_preview);
    }

    // Locking read-only mode also stops any active reactive stream cleanly.
    service
        .execute(CommandRequest {
            command: AulaCommand::SetReactiveMode(ReactiveStreamMode::Telemetry),
            dry_run: false,
            confirm_persistent_write: false,
        })
        .unwrap();
    let locked_snap = service.set_read_only_mode(true).unwrap();
    assert_eq!(locked_snap.reactive_mode, ReactiveStreamMode::Off);

    let _ = fs::remove_dir_all(&temp_root);
}

#[test]
#[ignore = "Requires connected AULA F87 Pro hardware and explicit user approval"]
fn live_f87pro_controlled_rgb_verification() {
    let service = AulaService::new_windows();
    let initial_snap = service.refresh().expect("refresh live hardware");
    assert_eq!(
        initial_snap.overview.connection_mode,
        ConnectionMode::UsbWired
    );
    assert_eq!(initial_snap.overview.vid_pid.as_deref(), Some("258A:010C"));
    assert!(
        initial_snap
            .overview
            .channels
            .iter()
            .any(|c| c.usage_page == 0xFF00 && c.feature_bytes == 520),
        "MI_01&COL06 (520B) channel missing"
    );

    let read_out = service
        .execute(CommandRequest {
            command: AulaCommand::ReadHardwareState,
            dry_run: false,
            confirm_persistent_write: false,
        })
        .expect("ReadHardwareState failed");
    assert!(read_out.executed);

    let verified_snap = service.snapshot().expect("snapshot after readback");
    assert_eq!(
        verified_snap.overview.identity_status,
        HardwareIdentityStatus::Verified {
            variant: AulaModelVariant::F87Pro,
            firmware_version: None,
        },
        "0x82 fingerprint did not identify AULA F87 Pro — aborting before any write"
    );

    let initial_backup_id = verified_snap
        .last_verified_hardware_backup_id
        .clone()
        .expect("initial hardware backup ID missing");
    let backup = service
        .store()
        .load_verified_backup(&initial_backup_id)
        .expect("load_verified_backup failed");
    assert_eq!(backup.origin, StateOrigin::VerifiedHardware);
    for prefix in ["led:", "rgb:", "layer0:", "layer1:"] {
        assert!(
            backup.raw_pages_hex.iter().any(|p| p.starts_with(prefix)),
            "backup missing page '{prefix}'"
        );
    }

    let init_light = verified_snap.active_profile.lighting.clone();
    let init_power = verified_snap.active_profile.power.clone();
    println!(
        "LIVE_INITIAL_STATE: effect={:?} brightness={} speed={} rainbow={} color=({}, {}, {}) debounce={} sleep={} backup_id={} store_root={}",
        init_light.effect,
        init_light.brightness,
        init_light.speed,
        init_light.rainbow_mode,
        init_light.primary_color.r,
        init_light.primary_color.g,
        init_light.primary_color.b,
        init_power.debounce_ms,
        init_power.sleep_timer_minutes,
        initial_backup_id,
        service.store().root_dir().display()
    );

    service.set_read_only_mode(false).expect("unlock session");

    let test_color = if init_light.effect == LightingEffect::Static
        && init_light.primary_color
            == (RgbColor {
                r: 0,
                g: 220,
                b: 255,
            }) {
        RgbColor {
            r: 255,
            g: 120,
            b: 0,
        }
    } else {
        RgbColor {
            r: 0,
            g: 220,
            b: 255,
        }
    };
    let test_cfg = LightingConfig {
        effect: LightingEffect::Static,
        brightness: 4,
        speed: 2,
        direction: LightingDirection::LeftToRight,
        primary_color: test_color,
        rainbow_mode: false,
    };

    let write_out = service
        .execute(CommandRequest {
            command: AulaCommand::CommitLighting(test_cfg.clone()),
            dry_run: false,
            confirm_persistent_write: true,
        })
        .expect("reversible CommitLighting failed");
    assert!(write_out.executed);
    assert!(!write_out.flash_write_skipped_unchanged);
    println!("LIVE_RGB_WRITE_VERIFIED: {:?}", test_cfg);

    std::thread::sleep(std::time::Duration::from_millis(500));

    let restore_out = service
        .execute(CommandRequest {
            command: AulaCommand::RestoreVerifiedBackup {
                backup_id: initial_backup_id.clone(),
            },
            dry_run: false,
            confirm_persistent_write: true,
        })
        .expect("RestoreVerifiedBackup failed");
    assert!(restore_out.executed);

    let _ = service
        .execute(CommandRequest {
            command: AulaCommand::ReadHardwareState,
            dry_run: false,
            confirm_persistent_write: false,
        })
        .expect("final ReadHardwareState failed");
    let final_snap = service.snapshot().expect("final snapshot");
    let final_light = &final_snap.active_profile.lighting;
    let final_power = &final_snap.active_profile.power;

    assert_eq!(final_light.effect, init_light.effect);
    assert_eq!(final_light.brightness, init_light.brightness);
    assert_eq!(final_light.speed, init_light.speed);
    assert_eq!(final_light.rainbow_mode, init_light.rainbow_mode);
    assert_eq!(final_light.primary_color, init_light.primary_color);
    assert_eq!(final_power.debounce_ms, init_power.debounce_ms);
    assert_eq!(
        final_power.sleep_timer_minutes,
        init_power.sleep_timer_minutes
    );

    service.set_read_only_mode(true).expect("relock session");
    println!("LIVE_F87PRO_VERIFICATION_OK");
}

#[test]
fn locate_prefers_hid_strings_and_refresh_uses_usb_metadata() {
    let usb_generic = DeviceIdentity {
        bus_type: BusType::Usb,
        device_class: DeviceClass::UsbDevice,
        vid: Some(0x258A),
        pid: Some(0x010C),
        manufacturer: Some("(Standart USB Ana Bilgisayar Denetleyicisi)".into()),
        product: Some("USB Bileşik Aygıt".into()),
        friendly_name: None,
        serial_number: None,
        instance_id: r"USB\VID_258A&PID_010C\SYNTHETIC_INSTANCE_0".into(),
        device_path: None,
        parent_instance_id: None,
        container_id: Some("{00000000-0000-4000-8000-00000000F870}".into()),
        hardware_ids: vec![],
        driver: DriverInfo::default(),
        hid: None,
        audio: None,
        bluetooth: None,
        matched_profile: Some("aula.f87.series.candidate".into()),
        capabilities: CapabilityMap::new(),
    };
    let mut hid_col06 = aula_hid_node("COL06", 1, 8, 520, CapabilityState::supported());
    hid_col06.manufacturer = Some("BY Tech".into());
    hid_col06.product = Some("Gaming Keyboard".into());

    let devices = vec![usb_generic, hid_col06];
    let located = locate_aula_channels(&devices).unwrap().unwrap();
    assert_eq!(located.manufacturer.as_deref(), Some("BY Tech"));
    assert_eq!(located.product.as_deref(), Some("Gaming Keyboard"));

    let temp_root = std::env::temp_dir().join("systemcore_aula_usb_meta_test");
    let _ = fs::remove_dir_all(&temp_root);

    let service = AulaService::with_backends(
        Arc::new(FakeDiscovery {
            devices: Mutex::new(devices),
            metadata: UsbDeviceMetadata {
                polling_interval_ms: Some(1),
                bcd_device: Some(0x0205),
                manufacturer: Some("USB String Vendor".into()),
                product: Some("USB String Keyboard".into()),
                serial_number: Some("SN-123".into()),
            },
        }),
        Arc::new(MockFactory {
            transports: Mutex::new(HashMap::new()),
        }),
        ProfileStore::with_root(&temp_root),
        VerificationPolicy::StrictHardwareVerified,
    );

    let snap = service.refresh().unwrap();
    assert_eq!(
        snap.overview.manufacturer.as_deref(),
        Some("USB String Vendor")
    );
    assert_eq!(
        snap.overview.product.as_deref(),
        Some("USB String Keyboard")
    );
    assert_eq!(snap.overview.serial_number.as_deref(), Some("SN-123"));
    assert_eq!(snap.overview.polling_rate_hz.value, Some(1000));
    assert_eq!(
        snap.overview.polling_rate_hz.provenance,
        DataProvenance::Estimated
    );
    assert!(!snap.overview.polling_rate_hz.is_measured());
    assert!(
        snap.overview
            .firmware_version
            .note
            .as_deref()
            .unwrap()
            .contains("0x0205")
    );

    let _ = fs::remove_dir_all(&temp_root);
}

#[test]
#[ignore = "Strictly read-only live inspection of 0x82/0x84/0x8A/0x83 responses"]
fn live_f87pro_readonly_block_inspection() {
    let discovery = WindowsDiscoveryBackend::new();
    let devices = discovery.discover_devices().expect("discover devices");
    let located = locate_aula_channels(&devices)
        .expect("locate channels")
        .expect("AULA device not found");
    assert_eq!(located.mode, ConnectionMode::UsbWired);
    let col06_path = located.col06_path.as_deref().expect("COL06 path missing");
    let factory = WindowsTransportFactory;
    let mut transport = factory
        .open_read_write(col06_path, Some(1))
        .expect("open COL06");

    let mut read_block = |op: AllowedOpcode, sub: u8, len: usize| -> Vec<u8> {
        let req = build_read_request(op, sub, len as u16).expect("build read request");
        std::thread::sleep(std::time::Duration::from_millis(20));
        transport.set_feature_report(&req).expect("SetFeature read");
        std::thread::sleep(std::time::Duration::from_millis(20));
        let raw = transport
            .get_feature_report(0x06, 520)
            .expect("GetFeature read");
        parse_feature_response(&raw, op as u8, len).expect("parse response")
    };

    let fp = read_block(AllowedOpcode::GetIdentity, 1, 6);
    println!("LIVE_RO_0x82_FINGERPRINT: [{}]", format_hex(&fp));

    let mut led = Vec::new();
    for _ in 0..5 {
        led = read_block(AllowedOpcode::GetLedConfig, 0, LED_BLOCK_LEN);
        if led_signature_ok(&led) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    println!(
        "LIVE_RO_0x84_LED: sig_ok={} debounce_raw=0x{:02X} effect_flag=0x{:02X} effect=0x{:02X} sleep_raw=0x{:02X} sig=[{:02X} {:02X}]",
        led_signature_ok(&led),
        led[0x03],
        led[0x09],
        led[0x0A],
        led[0x18],
        led[0x7E],
        led[0x7F]
    );
    println!("LIVE_RO_0x84_HEX: {}", format_hex(&led));
    if let Ok(arr) = <[u8; LED_BLOCK_LEN]>::try_from(led.as_slice()) {
        println!("LIVE_RO_0x84_PARSED: {:?}", parse_led_block(&arr));
    }

    let mut rgb = Vec::new();
    for _ in 0..5 {
        rgb = read_block(AllowedOpcode::GetRgbPalette, 0, RGB_PALETTE_LEN);
        if rgb_signature_ok(&rgb) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    println!(
        "LIVE_RO_0x8A_RGB: sig_ok={} sig=[{:02X} {:02X}] seg1=[{}]",
        rgb_signature_ok(&rgb),
        rgb[0x1FA],
        rgb[0x1FB],
        format_hex(&rgb[21..42])
    );

    for layer in [0u8, 1u8] {
        let mut mat = Vec::new();
        for _ in 0..5 {
            mat = read_block(AllowedOpcode::GetMatrix, layer, MATRIX_LAYER_LEN);
            if matrix_signature_ok(&mat) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        println!(
            "LIVE_RO_0x83_LAYER{layer}: sig_ok={} esc=[{}] a=[{}] space=[{}] fn=[{}] sig=[{}]",
            matrix_signature_ok(&mat),
            format_hex(&mat[0..4]),
            format_hex(&mat[9 * 4..9 * 4 + 4]),
            format_hex(&mat[35 * 4..35 * 4 + 4]),
            format_hex(&mat[59 * 4..59 * 4 + 4]),
            format_hex(&mat[508..512]),
        );
    }

    assert!(led_signature_ok(&led), "0x84 missing 5A A5");
    assert!(rgb_signature_ok(&rgb), "0x8A missing 5A A5");
}

#[test]
#[ignore = "Strictly read-only live inspection of 0x82/0x84(side)/0x85(macros)/0x86(per-key) responses"]
fn live_f87pro_readonly_extended_inspection() {
    let discovery = WindowsDiscoveryBackend::new();
    let devices = discovery.discover_devices().expect("discover devices");
    let located = locate_aula_channels(&devices)
        .expect("locate channels")
        .expect("AULA device not found");
    assert_eq!(located.mode, ConnectionMode::UsbWired);
    let col06_path = located.col06_path.as_deref().expect("COL06 path missing");
    let mut transport = WindowsTransportFactory
        .open_read_write(col06_path, Some(1))
        .expect("open COL06");

    let mut read_block = |op: AllowedOpcode, sub: u8, len: usize| -> Result<Vec<u8>, AulaError> {
        let req = build_read_request(op, sub, len as u16)?;
        std::thread::sleep(std::time::Duration::from_millis(20));
        transport
            .set_feature_report(&req)
            .map_err(AulaError::Core)?;
        std::thread::sleep(std::time::Duration::from_millis(20));
        let raw = transport
            .get_feature_report(0x06, 520)
            .map_err(AulaError::Core)?;
        parse_feature_response(&raw, op as u8, len)
    };

    let fp = read_block(AllowedOpcode::GetIdentity, 1, 6).expect("read 0x82");
    println!("LIVE_RO_EXT_0x82: [{}]", format_hex(&fp));

    let led = read_block(AllowedOpcode::GetLedConfig, 0, LED_BLOCK_LEN).expect("read 0x84");
    println!(
        "LIVE_RO_EXT_0x84_SIDE: mode=0x{:02X} color=0x{:02X} bright=0x{:02X} speed=0x{:02X}",
        led[0x12], led[0x13], led[0x14], led[0x15]
    );

    match read_block(AllowedOpcode::GetPerKey, 0, PER_KEY_BLOCK_LEN)
        .or_else(|_| read_block(AllowedOpcode::GetPerKey, 0, PER_KEY_COMPACT_LEN))
    {
        Ok(pk) => {
            let tail = if pk.len() == PER_KEY_BLOCK_LEN {
                format_hex(&pk[378..384])
            } else {
                "none(378B)".to_string()
            };
            println!(
                "LIVE_RO_EXT_0x86_PERKEY: len={} head32=[{}] tail=[{tail}]",
                pk.len(),
                format_hex(&pk[..32])
            );
        }
        Err(err) => println!("LIVE_RO_EXT_0x86_PERKEY: ERR({err})"),
    }

    let mut macro_buf = [0u8; MACRO_TABLE_LEN];
    for chunk in 0..MACRO_CHUNK_COUNT {
        let req = build_macro_chunk_request(AllowedOpcode::GetMacros, chunk, None)
            .expect("build 0x85 req");
        std::thread::sleep(std::time::Duration::from_millis(20));
        transport.set_feature_report(&req).expect("SetFeature 0x85");
        std::thread::sleep(std::time::Duration::from_millis(20));
        let raw = transport
            .get_feature_report(0x06, 520)
            .expect("GetFeature 0x85");
        let payload = parse_feature_response(&raw, AllowedOpcode::GetMacros as u8, 512)
            .expect("parse 0x85 chunk");
        let start = usize::from(chunk) * 512;
        macro_buf[start..start + 512].copy_from_slice(&payload);
    }
    let parsed_macros = parse_macro_table(&macro_buf);
    println!(
        "LIVE_RO_EXT_0x85_MACROS: head32=[{}] parse_result={:?}",
        format_hex(&macro_buf[..32]),
        parsed_macros.as_ref().map(Vec::len)
    );
}

#[test]
#[ignore = "Requires connected AULA F87 Pro hardware and explicit consolidated user approval"]
fn live_f87pro_remaining_capabilities_reversible_validation() {
    let mut mock_verified = BTreeSet::new();
    for cap in [
        AulaCapabilityId::RgbEffects,
        AulaCapabilityId::LightingParameters,
        AulaCapabilityId::VerifiedHardwareBackup,
        AulaCapabilityId::DebounceConfig,
        AulaCapabilityId::SleepTimer,
        AulaCapabilityId::KeyRemapping,
        AulaCapabilityId::FnLayerRemap,
        AulaCapabilityId::Macros,
        AulaCapabilityId::SideLighting,
        AulaCapabilityId::PerKeyRgb,
    ] {
        mock_verified.insert(cap);
    }

    let service = AulaService::with_backends(
        Arc::new(WindowsDiscoveryBackend::new()),
        Arc::new(WindowsTransportFactory),
        ProfileStore::default_user_store(),
        VerificationPolicy::MockTestVerified(mock_verified),
    );

    let initial_snap = service.refresh().expect("refresh live hardware");
    assert_eq!(
        initial_snap.overview.connection_mode,
        ConnectionMode::UsbWired
    );
    assert_eq!(initial_snap.overview.vid_pid.as_deref(), Some("258A:010C"));

    // Read-only hardware baseline inspection before any write test.
    let col06_path = initial_snap
        .overview
        .channels
        .iter()
        .find(|c| c.usage_page == 0xFF00 && c.feature_bytes == 520)
        .map(|c| c.device_path.clone())
        .expect("COL06 path missing");
    let raw_read_block = |op: AllowedOpcode, sub: u8, len: usize| -> Result<Vec<u8>, AulaError> {
        let mut t = WindowsTransportFactory
            .open_read_write(&col06_path, Some(1))
            .expect("open COL06");
        let req = build_read_request(op, sub, len as u16)?;
        std::thread::sleep(std::time::Duration::from_millis(20));
        t.set_feature_report(&req).map_err(AulaError::Core)?;
        std::thread::sleep(std::time::Duration::from_millis(20));
        let raw = t.get_feature_report(0x06, 520).map_err(AulaError::Core)?;
        parse_feature_response(&raw, op as u8, len)
    };
    let read_macros_raw = || -> [u8; MACRO_TABLE_LEN] {
        let mut t = WindowsTransportFactory
            .open_read_write(&col06_path, Some(1))
            .expect("open COL06");
        let mut buf = [0u8; MACRO_TABLE_LEN];
        for chunk in 0..MACRO_CHUNK_COUNT {
            let req =
                build_macro_chunk_request(AllowedOpcode::GetMacros, chunk, None).expect("req");
            std::thread::sleep(std::time::Duration::from_millis(20));
            t.set_feature_report(&req).expect("SetFeature 0x85");
            std::thread::sleep(std::time::Duration::from_millis(20));
            let raw = t.get_feature_report(0x06, 520).expect("GetFeature 0x85");
            let payload =
                parse_feature_response(&raw, AllowedOpcode::GetMacros as u8, 512).expect("parse");
            let start = usize::from(chunk) * 512;
            buf[start..start + 512].copy_from_slice(&payload);
        }
        buf
    };

    let fp = raw_read_block(AllowedOpcode::GetIdentity, 1, 6).expect("0x82 identity");
    assert!(
        fp == F87PRO_ALT_IDENTITY_FINGERPRINT || fp == F87PRO_IDENTITY_FINGERPRINT,
        "unexpected 0x82 fingerprint [{}] (expected F87 Pro)",
        format_hex(&fp)
    );
    let init_led: [u8; LED_BLOCK_LEN] = raw_read_block(AllowedOpcode::GetLedConfig, 0, 128)
        .expect("0x84")
        .try_into()
        .expect("128B");
    let init_rgb: [u8; RGB_PALETTE_LEN] = raw_read_block(AllowedOpcode::GetRgbPalette, 0, 512)
        .expect("0x8A")
        .try_into()
        .expect("512B");
    let init_l0: [u8; MATRIX_LAYER_LEN] = raw_read_block(AllowedOpcode::GetMatrix, 0, 512)
        .expect("0x83 layer0")
        .try_into()
        .expect("512B");
    let init_l1: [u8; MATRIX_LAYER_LEN] = raw_read_block(AllowedOpcode::GetMatrix, 1, 512)
        .expect("0x83 layer1")
        .try_into()
        .expect("512B");
    let init_macros = read_macros_raw();
    let init_perkey = raw_read_block(AllowedOpcode::GetPerKey, 0, PER_KEY_BLOCK_LEN)
        .or_else(|_| raw_read_block(AllowedOpcode::GetPerKey, 0, PER_KEY_COMPACT_LEN))
        .ok();

    let mut pages = vec![
        format!("led:{}", format_hex(&init_led)),
        format!("rgb:{}", format_hex(&init_rgb)),
        format!("layer0:{}", format_hex(&init_l0)),
        format!("layer1:{}", format_hex(&init_l1)),
        format!("macros:{}", format_hex(&init_macros)),
    ];
    if let Some(pk) = &init_perkey {
        pages.push(format!("perkey:{}", format_hex(pk)));
    }
    let baseline_id = "hw_backup_live_suite_baseline";
    let baseline_record = HardwareBackupRecord::from_verified_pages(
        baseline_id,
        "2026-12-13T00:00:00Z",
        "258A:010C",
        None,
        pages,
        StateOrigin::VerifiedHardware,
    )
    .expect("create baseline backup record");
    service
        .store()
        .save_verified_backup(&baseline_record)
        .expect("save baseline backup");
    println!("LIVE_BASELINE_BACKUP_SAVED: {baseline_id}");

    let init_parsed = parse_led_block(&init_led).expect("parse init_led");
    service.set_read_only_mode(false).expect("unlock session");

    let restore_baseline = || {
        let out = service
            .execute(CommandRequest {
                command: AulaCommand::RestoreVerifiedBackup {
                    backup_id: baseline_id.to_string(),
                },
                dry_run: false,
                confirm_persistent_write: true,
            })
            .expect("restore baseline backup failed");
        assert!(out.executed);
        assert_eq!(
            raw_read_block(AllowedOpcode::GetLedConfig, 0, 128).expect("re-read 0x84"),
            init_led
        );
        assert_eq!(
            raw_read_block(AllowedOpcode::GetRgbPalette, 0, 512).expect("re-read 0x8A"),
            init_rgb
        );
        assert_eq!(
            raw_read_block(AllowedOpcode::GetMatrix, 0, 512).expect("re-read 0x83 l0"),
            init_l0
        );
        assert_eq!(
            raw_read_block(AllowedOpcode::GetMatrix, 1, 512).expect("re-read 0x83 l1"),
            init_l1
        );
        assert_eq!(read_macros_raw(), init_macros);
        if let Some(pk) = &init_perkey {
            assert_eq!(
                raw_read_block(AllowedOpcode::GetPerKey, 0, pk.len()).expect("re-read 0x86"),
                *pk
            );
        }
    };

    // 1. DebounceConfig
    let test_debounce = if init_parsed.debounce_stage == 3 {
        4
    } else {
        3
    };
    service
        .execute(CommandRequest {
            command: AulaCommand::SetDebounce(test_debounce),
            dry_run: false,
            confirm_persistent_write: true,
        })
        .expect("SetDebounce failed");
    assert_eq!(
        raw_read_block(AllowedOpcode::GetLedConfig, 0, 128).expect("readback")[0x03],
        test_debounce - 1
    );
    restore_baseline();
    let debounce_res = "PASS";

    // 2. SleepTimer
    let test_sleep = if init_parsed.sleep_minutes == 5 {
        10
    } else {
        5
    };
    service
        .execute(CommandRequest {
            command: AulaCommand::SetSleepTimer(test_sleep),
            dry_run: false,
            confirm_persistent_write: true,
        })
        .expect("SetSleepTimer failed");
    assert_eq!(
        raw_read_block(AllowedOpcode::GetLedConfig, 0, 128).expect("readback")[0x18],
        test_sleep * 2
    );
    restore_baseline();
    let sleep_res = "PASS";

    // 3. KeyRemapping (Base layer 0: pause slot 96 -> F13 0x68)
    service
        .execute(CommandRequest {
            command: AulaCommand::ApplyKeymap(KeymapConfig {
                bindings: vec![KeyBinding {
                    key_id: "pause".into(),
                    layer: KeyLayer::Base,
                    action: KeyAction::Standard { hid_usage: 0x68 },
                }],
            }),
            dry_run: false,
            confirm_persistent_write: true,
        })
        .expect("ApplyKeymap Base failed");
    assert_eq!(
        &raw_read_block(AllowedOpcode::GetMatrix, 0, 512).expect("readback")[96 * 4..96 * 4 + 4],
        &[0x00, 0x00, 0x00, 0x68]
    );
    restore_baseline();
    let keymap_base_res = "PASS";

    // 4. FnLayerRemap (Fn layer 1: pause slot 96 -> Consumer 0x00CD)
    service
        .execute(CommandRequest {
            command: AulaCommand::ApplyKeymap(KeymapConfig {
                bindings: vec![KeyBinding {
                    key_id: "pause".into(),
                    layer: KeyLayer::Fn,
                    action: KeyAction::Consumer { usage_id: 0x00CD },
                }],
            }),
            dry_run: false,
            confirm_persistent_write: true,
        })
        .expect("ApplyKeymap Fn failed");
    assert_eq!(
        &raw_read_block(AllowedOpcode::GetMatrix, 1, 512).expect("readback")[96 * 4..96 * 4 + 4],
        &[0x02, 0x00, 0x00, 0xCD]
    );
    restore_baseline();
    let keymap_fn_res = "PASS";

    // 5. Macros
    service
        .execute(CommandRequest {
            command: AulaCommand::ApplyMacro(MacroDefinition {
                id: "verify-test".into(),
                name: "VerifyTest".into(),
                repeat_mode: MacroRepeatMode::Once,
                steps: vec![
                    MacroStep::KeyDown { hid_usage: 0x68 },
                    MacroStep::DelayMs { ms: 20 },
                    MacroStep::KeyUp { hid_usage: 0x68 },
                ],
            }),
            dry_run: false,
            confirm_persistent_write: true,
        })
        .expect("ApplyMacro failed");
    assert!(
        !parse_macro_table(&read_macros_raw())
            .expect("parse updated macros")
            .is_empty()
    );
    restore_baseline();
    let macro_res = "PASS";

    // 6. SideLighting (0x12..=0x15)
    let test_side = if init_parsed.side_mode == SideLightMode::Static {
        SideLightConfig {
            mode: SideLightMode::Breathing,
            brightness: 2,
            speed: 1,
            color: RgbColor { r: 255, g: 0, b: 0 },
        }
    } else {
        SideLightConfig {
            mode: SideLightMode::Static,
            brightness: 2,
            speed: 1,
            color: RgbColor { r: 255, g: 0, b: 0 },
        }
    };
    let expected_side_mode = if init_parsed.side_mode == SideLightMode::Static {
        2u8
    } else {
        3u8
    };
    service
        .execute(CommandRequest {
            command: AulaCommand::SetSideLight(test_side),
            dry_run: false,
            confirm_persistent_write: true,
        })
        .expect("SetSideLight failed");
    let side_rb = raw_read_block(AllowedOpcode::GetLedConfig, 0, 128).expect("readback");
    assert_eq!(&side_rb[0x12..=0x15], &[expected_side_mode, 0, 2, 1]);
    restore_baseline();
    let side_res = "PASS";

    // 7. PerKeyRgb (0x86/0x06 + custom flag)
    let perkey_res = if let Some(init_pk) = &init_perkey {
        let entries = vec![
            PerKeyColorEntry {
                key_id: "esc".into(),
                color: RgbColor { r: 255, g: 0, b: 0 },
            },
            PerKeyColorEntry {
                key_id: "a".into(),
                color: RgbColor { r: 0, g: 255, b: 0 },
            },
            PerKeyColorEntry {
                key_id: "space".into(),
                color: RgbColor { r: 0, g: 0, b: 255 },
            },
        ];
        service
            .execute(CommandRequest {
                command: AulaCommand::CommitPerKey(entries),
                dry_run: false,
                confirm_persistent_write: true,
            })
            .expect("CommitPerKey failed");
        let pk_rb =
            raw_read_block(AllowedOpcode::GetPerKey, 0, init_pk.len()).expect("readback 0x86");
        assert_eq!(pk_rb[0], 255);
        assert_eq!(pk_rb[PER_KEY_PLANE_LEN + 9], 255);
        assert_eq!(pk_rb[2 * PER_KEY_PLANE_LEN + 35], 255);
        let led_rb = raw_read_block(AllowedOpcode::GetLedConfig, 0, 128).expect("readback 0x84");
        assert_eq!(&led_rb[0x09..=0x0A], &[1, 21]);
        restore_baseline();
        "PASS"
    } else {
        "SKIP_0x86_UNSUPPORTED"
    };

    // 8. Volatile 0x08 real-time non-mutation check
    let stream_entries = vec![
        PerKeyColorEntry {
            key_id: "esc".into(),
            color: RgbColor { r: 255, g: 0, b: 0 },
        },
        PerKeyColorEntry {
            key_id: "a".into(),
            color: RgbColor { r: 0, g: 255, b: 0 },
        },
    ];
    for _ in 0..5 {
        service
            .execute(CommandRequest {
                command: AulaCommand::PreviewPerKey(stream_entries.clone()),
                dry_run: false,
                confirm_persistent_write: false,
            })
            .expect("PreviewPerKey failed");
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    std::thread::sleep(std::time::Duration::from_millis(500));
    assert_eq!(
        raw_read_block(AllowedOpcode::GetLedConfig, 0, 128).expect("re-read 0x84"),
        init_led
    );
    assert_eq!(
        raw_read_block(AllowedOpcode::GetRgbPalette, 0, 512).expect("re-read 0x8A"),
        init_rgb
    );
    assert_eq!(
        raw_read_block(AllowedOpcode::GetMatrix, 0, 512).expect("re-read 0x83 l0"),
        init_l0
    );
    assert_eq!(
        raw_read_block(AllowedOpcode::GetMatrix, 1, 512).expect("re-read 0x83 l1"),
        init_l1
    );
    if let Some(pk) = &init_perkey {
        assert_eq!(
            raw_read_block(AllowedOpcode::GetPerKey, 0, pk.len()).expect("re-read 0x86"),
            *pk
        );
    }

    service.set_read_only_mode(true).expect("relock session");
    println!(
        "LIVE_REMAINING_CAPS_SUMMARY: debounce={debounce_res} sleep={sleep_res} keymap_base={keymap_base_res} keymap_fn={keymap_fn_res} macros={macro_res} side={side_res} perkey={perkey_res} volatile_0x08_non_mutating=PASS"
    );
}

fn auto_verify_service(
    tag: &str,
) -> (
    AulaService,
    Arc<FakeDiscovery>,
    Arc<Mutex<FakeF87ProState>>,
    std::path::PathBuf,
) {
    let devices = wired_test_devices();
    let col06_info = devices[3].hid.clone().unwrap();
    let hw_state = Arc::new(Mutex::new(FakeF87ProState::new(col06_info)));
    let temp_root = std::env::temp_dir().join(format!("systemcore_aula_autoverify_{tag}"));
    let _ = fs::remove_dir_all(&temp_root);
    let discovery = Arc::new(FakeDiscovery {
        devices: Mutex::new(devices),
        metadata: UsbDeviceMetadata {
            polling_interval_ms: Some(1),
            bcd_device: Some(0x0100),
            ..Default::default()
        },
    });
    let service = AulaService::with_backends(
        discovery.clone(),
        Arc::new(FakeF87ProFactory(Arc::clone(&hw_state))),
        ProfileStore::with_root(&temp_root),
        VerificationPolicy::StrictHardwareVerified,
    )
    .with_io_delays(false)
    .with_auto_verify(true);
    (service, discovery, hw_state, temp_root)
}

const VERIFIED_F87PRO_CAPS: [AulaCapabilityId; 13] = [
    AulaCapabilityId::HardwareIdentity,
    AulaCapabilityId::RgbEffects,
    AulaCapabilityId::LightingParameters,
    AulaCapabilityId::PerKeyRgb,
    AulaCapabilityId::SideLighting,
    AulaCapabilityId::KeyRemapping,
    AulaCapabilityId::FnLayerRemap,
    AulaCapabilityId::Macros,
    AulaCapabilityId::DebounceConfig,
    AulaCapabilityId::SleepTimer,
    AulaCapabilityId::VerifiedHardwareBackup,
    AulaCapabilityId::MusicReactiveLighting,
    AulaCapabilityId::TelemetryReactiveLighting,
];

#[test]
fn refresh_auto_verifies_identity_hydrates_real_state_and_never_writes() {
    let (service, _discovery, hw_state, temp_root) = auto_verify_service("ok");

    assert!(!service.snapshot().unwrap().initialized);
    let snap = service.refresh().unwrap();

    assert!(snap.initialized);
    assert!(snap.revision > 0);
    assert_eq!(
        snap.overview.identity_status,
        HardwareIdentityStatus::Verified {
            variant: AulaModelVariant::F87Pro,
            firmware_version: None,
        }
    );
    for cap in VERIFIED_F87PRO_CAPS {
        let entry = snap.capabilities.iter().find(|c| c.id == cap).unwrap();
        assert!(entry.state.is_supported(), "{cap:?} must be Supported");
    }
    for cap in [
        AulaCapabilityId::BatteryRead,
        AulaCapabilityId::FirmwareRead,
        AulaCapabilityId::HardwareProfiles,
        AulaCapabilityId::PowerManagement,
        AulaCapabilityId::PollingRateWrite,
    ] {
        let entry = snap.capabilities.iter().find(|c| c.id == cap).unwrap();
        assert!(
            matches!(entry.state, CapabilityState::Unsupported { .. }),
            "{cap:?} must stay Unsupported"
        );
    }

    // Real hardware values, not the default draft.
    assert_eq!(
        snap.active_profile.state_origin,
        StateOrigin::VerifiedHardware
    );
    assert_eq!(
        snap.active_profile.lighting.effect,
        LightingEffect::NeonStream
    );
    assert_eq!(snap.active_profile.power.debounce_ms, 2);
    assert_eq!(snap.active_profile.power.sleep_timer_minutes, 5);

    // Session metadata and audit reflect the verification; the session stays read-only.
    let session = snap.session.clone().unwrap();
    assert!(session.verified_at_utc.is_some());
    assert_eq!(
        session.identity_fingerprint.as_deref(),
        Some(system_protocol::format_hex(&F87PRO_IDENTITY_FINGERPRINT).as_str())
    );
    assert!(snap.read_only_mode);
    assert!(
        snap.audit_log
            .iter()
            .any(|a| a.command_name == "auto_verify_identity" && a.outcome == "ok")
    );

    // Verification is strictly read-only: zero flash/register writes, no backup files created.
    assert_eq!(hw_state.lock().unwrap().write_count, 0);
    assert!(snap.last_verified_hardware_backup_id.is_none());

    // Writes still need the explicit unlock.
    assert!(matches!(
        service
            .execute(CommandRequest {
                command: AulaCommand::SetDebounce(3),
                dry_run: false,
                confirm_persistent_write: true,
            })
            .unwrap_err(),
        AulaError::ReadOnlySession(_)
    ));
    assert_eq!(hw_state.lock().unwrap().write_count, 0);

    // Subsequent polls keep the verified session (no duplicate session, no re-verification).
    let again = service.poll().unwrap();
    assert_eq!(again.session.unwrap().session_id, session.session_id);
    assert!(again.revision > snap.revision);

    let _ = fs::remove_dir_all(&temp_root);
}

#[test]
fn disconnect_and_device_replacement_invalidate_verified_session() {
    let (service, discovery, hw_state, temp_root) = auto_verify_service("invalidate");
    let first = service.refresh().unwrap();
    let first_session = first.session.clone().unwrap();
    assert!(matches!(
        first.overview.identity_status,
        HardwareIdentityStatus::Verified { .. }
    ));

    // Disconnect: verified identity and capabilities are dropped immediately.
    let saved = std::mem::take(&mut *discovery.devices.lock().unwrap());
    let gone = service.poll().unwrap();
    assert_eq!(gone.overview.connection_mode, ConnectionMode::Disconnected);
    assert!(gone.session.is_none());
    assert!(matches!(
        gone.overview.identity_status,
        HardwareIdentityStatus::UnverifiedCandidate { .. }
    ));
    assert!(
        gone.capabilities
            .iter()
            .filter(|c| VERIFIED_F87PRO_CAPS.contains(&c.id)
                && c.id != AulaCapabilityId::HardwareIdentity)
            .all(|c| !c.state.is_supported())
    );

    // Reconnect: a brand new session is verified again automatically.
    *discovery.devices.lock().unwrap() = saved.clone();
    let back = service.poll().unwrap();
    let back_session = back.session.clone().unwrap();
    assert!(back_session.session_id > first_session.session_id);
    assert!(matches!(
        back.overview.identity_status,
        HardwareIdentityStatus::Verified { .. }
    ));

    // Replacement by a different physical device (new container) that reports an unknown
    // fingerprint must NOT inherit the previous verification.
    hw_state.lock().unwrap().identity = [1, 2, 3, 4, 5, 6];
    let mut replaced = saved;
    for dev in &mut replaced {
        if dev.vid == Some(0x258A) {
            dev.container_id = Some("{REPLACEMENT-CONTAINER}".into());
        }
    }
    *discovery.devices.lock().unwrap() = replaced;
    let swapped = service.poll().unwrap();
    assert!(swapped.session.unwrap().session_id > back_session.session_id);
    assert!(matches!(
        swapped.overview.identity_status,
        HardwareIdentityStatus::UnverifiedCandidate { .. }
    ));
    let hw_id = swapped
        .capabilities
        .iter()
        .find(|c| c.id == AulaCapabilityId::HardwareIdentity)
        .unwrap();
    assert!(matches!(hw_id.state, CapabilityState::Unknown { .. }));
    assert!(
        !swapped
            .capabilities
            .iter()
            .find(|c| c.id == AulaCapabilityId::RgbEffects)
            .unwrap()
            .state
            .is_supported()
    );
    assert_eq!(hw_state.lock().unwrap().write_count, 0);

    // Diagnostics only describe the current session.
    let bundle = service.diagnostics_bundle().unwrap();
    let current_id = service.snapshot().unwrap().session.unwrap().session_id;
    assert_eq!(bundle.session.unwrap().session_id, current_id);
    assert!(
        bundle
            .audit_log
            .iter()
            .any(|a| a.command_name == "device_connected")
    );

    let _ = fs::remove_dir_all(&temp_root);
}

#[test]
fn failed_auto_verification_is_reported_rate_limited_and_retried_on_explicit_refresh() {
    let (service, _discovery, hw_state, temp_root) = auto_verify_service("failure");
    hw_state.lock().unwrap().identity = [1, 2, 3, 4, 5, 6];

    let failed = service.refresh().unwrap();
    match &failed.overview.identity_status {
        HardwareIdentityStatus::UnverifiedCandidate { reason } => {
            assert!(reason.contains("verification failed"), "{reason}");
        }
        other => panic!("expected unverified candidate, got {other:?}"),
    }
    assert!(
        failed
            .audit_log
            .iter()
            .any(|a| a.command_name == "auto_verify_identity" && a.outcome == "error")
    );

    // Keyboard now answers correctly, but background polls are rate-limited after a failure.
    hw_state.lock().unwrap().identity = F87PRO_IDENTITY_FINGERPRINT;
    let limited = service.poll().unwrap();
    assert!(matches!(
        limited.overview.identity_status,
        HardwareIdentityStatus::UnverifiedCandidate { .. }
    ));

    // An explicit refresh retries immediately and succeeds.
    let verified = service.refresh().unwrap();
    assert!(matches!(
        verified.overview.identity_status,
        HardwareIdentityStatus::Verified { .. }
    ));
    assert_eq!(hw_state.lock().unwrap().write_count, 0);

    let _ = fs::remove_dir_all(&temp_root);
}

#[test]
#[ignore = "Strictly read-only live verification of AulaService::new_windows() auto-verify"]
fn live_f87pro_service_auto_verify_snapshot() {
    let service = AulaService::new_windows();
    let snap = service.refresh().expect("live AulaService::refresh()");
    assert!(snap.initialized);
    assert_eq!(
        snap.overview.identity_status,
        HardwareIdentityStatus::Verified {
            variant: AulaModelVariant::F87Pro,
            firmware_version: None,
        }
    );
    assert_eq!(
        snap.active_profile.state_origin,
        StateOrigin::VerifiedHardware
    );
    assert!(snap.read_only_mode);
    let supported_caps: Vec<_> = snap
        .capabilities
        .iter()
        .filter(|c| c.state.is_supported())
        .map(|c| c.id)
        .collect();
    let unsupported_caps: Vec<_> = snap
        .capabilities
        .iter()
        .filter(|c| matches!(c.state, CapabilityState::Unsupported { .. }))
        .map(|c| c.id)
        .collect();
    let unverified_caps: Vec<_> = snap
        .capabilities
        .iter()
        .filter(|c| matches!(c.state, CapabilityState::Unknown { .. }))
        .map(|c| c.id)
        .collect();
    println!(
        "LIVE_SERVICE_SNAPSHOT: rev={} session={:?} conn={:?} mode={:?} vid_pid={:?} origin={:?}",
        snap.revision,
        snap.session,
        snap.overview.connection_state,
        snap.overview.connection_mode,
        snap.overview.vid_pid,
        snap.active_profile.state_origin
    );
    println!(
        "LIVE_SERVICE_PROFILE: lighting={:?} side={:?} power={:?} per_key_count={} keymap_count={}",
        snap.active_profile.lighting,
        snap.active_profile.side_light,
        snap.active_profile.power,
        snap.active_profile.per_key.len(),
        snap.active_profile.keymap.bindings.len()
    );
    println!(
        "LIVE_SERVICE_CAPS: supported={} unsupported={} unverified={}",
        supported_caps.len(),
        unsupported_caps.len(),
        unverified_caps.len()
    );
    let bundle = service.diagnostics_bundle().expect("diagnostics_bundle");
    println!(
        "LIVE_SERVICE_DIAG: schema={} audit_len={}",
        bundle.schema_version,
        bundle.audit_log.len()
    );
}

#[test]
fn dry_run_refresh_performs_zero_hid_writes_and_set_active_profile_downgrades_origin() {
    let temp_root = std::env::temp_dir().join("systemcore_aula_safety_regression");
    let _ = fs::remove_dir_all(&temp_root);

    let service = AulaService::with_backends(
        Arc::new(FakeDiscovery {
            devices: Mutex::new(wired_test_devices()),
            metadata: UsbDeviceMetadata::default(),
        }),
        Arc::new(MockFactory {
            transports: Mutex::new(HashMap::new()),
        }),
        ProfileStore::with_root(&temp_root),
        VerificationPolicy::StrictHardwareVerified,
    )
    .with_io_delays(false)
    .with_auto_verify(false);

    let dry = service
        .execute(CommandRequest {
            command: AulaCommand::RefreshDevice,
            dry_run: true,
            confirm_persistent_write: false,
        })
        .unwrap();
    assert!(dry.dry_run);
    assert!(!dry.executed);

    let mut spoofed = ProfileStore::default_template_profile();
    spoofed.state_origin = StateOrigin::VerifiedHardware;
    let snap = service.set_active_profile(spoofed).unwrap();
    assert_eq!(snap.active_profile.state_origin, StateOrigin::CachedLocal);
    let _ = fs::remove_dir_all(&temp_root);
}
