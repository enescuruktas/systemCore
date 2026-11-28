use std::sync::atomic::AtomicBool;
use std::time::Duration;
use system_core::{
    BusType, Capability, CapabilityMap, CapabilityState, DescriptorSource, DeviceClass,
    DeviceIdentity, DriverInfo, HidInterfaceInfo, HidReportKind, ProtocolCodec,
};
use system_devices::DeviceRegistry;
use system_diagnostics::{MonitorOptions, ReportIdGroup, monitor_transport};
use system_protocol::{RawHidReportCodec, parse_hid_report_descriptor};
use system_transport::{MockHidTransport, MockReadEvent};

/// End-to-end integration test over mock transport verifying:
/// 1. ULTIMA profile capability evaluation (never fabricates 2.4 GHz battery)
/// 2. Descriptor parsing & explicit Report ID extraction
/// 3. Read-only GetInputReport + GetFeatureReport probing
/// 4. Passive timeout, packet capture, Windows zero-padding detection, and disconnect handling
/// 5. Structured JSON export serialization
#[test]
fn end_to_end_mock_hid_diagnostic_pipeline() {
    let registry = DeviceRegistry::with_builtin_profiles();

    let mut ultima_if4 = DeviceIdentity {
        bus_type: BusType::Hid,
        device_class: DeviceClass::HidInterface,
        vid: Some(0x0600),
        pid: Some(0x036C),
        manufacturer: Some("THI Headphone".into()),
        product: Some("ULTIMA_2.4G".into()),
        friendly_name: None,
        serial_number: None,
        instance_id: r"HID\VID_0600&PID_036C&MI_04\7&1234".into(),
        device_path: Some(r"\\?\hid#vid_0600&pid_036c&mi_04#mock".into()),
        parent_instance_id: None,
        container_id: None,
        hardware_ids: vec![],
        driver: DriverInfo::default(),
        hid: Some(HidInterfaceInfo {
            usage_page: 0x000C,
            usage: 0x0001,
            interface_number: Some(4),
            input_report_byte_length: 32,
            output_report_byte_length: 32,
            feature_report_byte_length: 0,
            ..Default::default()
        }),
        audio: None,
        bluetooth: None,
        matched_profile: None,
        capabilities: CapabilityMap::new(),
    };

    registry.enrich_device(&mut ultima_if4);
    assert_eq!(
        ultima_if4.matched_profile.as_deref(),
        Some("gamepower.ultima.wireless")
    );
    assert!(matches!(
        ultima_if4.capabilities.get(&Capability::BatteryRead),
        CapabilityState::Unknown { .. }
    ));

    // Set up mock transport with synthetic Interface 4 descriptor (0x03/3B, 0xBC/16B, 0xFD/32B)
    let descriptor_bytes = vec![
        0x05, 0x0C, 0x09, 0x01, 0xA1, 0x01, 0x85, 0x03, 0x75, 0x08, 0x95, 0x02, 0x81, 0x00, 0x85,
        0xBC, 0x75, 0x08, 0x95, 0x0F, 0x81, 0x02, 0x91, 0x02, 0x85, 0xFD, 0x75, 0x08, 0x95, 0x1F,
        0x81, 0x02, 0x91, 0x02, 0xC0,
    ];
    let parsed = parse_hid_report_descriptor(&descriptor_bytes).unwrap();
    assert_eq!(parsed.input_report_ids(), vec![0x03, 0xBC, 0xFD]);

    let mut mock = MockHidTransport::new(
        ultima_if4.device_path.clone().unwrap(),
        ultima_if4.hid.clone().unwrap(),
    );
    mock.set_descriptor(
        descriptor_bytes,
        DescriptorSource::WindowsHidApiReconstructed,
        "Synthetic IF4 descriptor for integration test",
    );

    // Static all-zero responses on 0xBC and 0xFD (simulating observed Windows behavior)
    let mut bc_zero = vec![0u8; 16];
    bc_zero[0] = 0xBC;
    mock.set_input_report(0xBC, bc_zero);

    let mut fd_zero = vec![0u8; 32];
    fd_zero[0] = 0xFD;
    mock.set_input_report(0xFD, fd_zero);

    // Passive traffic: timeout -> volume press on report 0x03 -> disconnect
    mock.push_read_event(MockReadEvent::Timeout);
    mock.push_read_event(MockReadEvent::Data(vec![0x03, 0xE9, 0x00]));
    mock.push_read_event(MockReadEvent::Disconnected("Device removed".into()));

    let cancel = AtomicBool::new(false);
    let opts = MonitorOptions {
        duration: Duration::from_secs(1),
        read_timeout: Duration::from_millis(50),
        probe_input_reports: true,
        probe_feature_reports: true,
        max_packets: 100,
    };

    let report = monitor_transport(
        &mut mock,
        &[ReportIdGroup {
            kind: HidReportKind::Input,
            report_ids: vec![0x03, 0xBC, 0xFD],
        }],
        &opts,
        &cancel,
    );

    assert_eq!(report.probes.len(), 3);
    assert_eq!(
        report.probes.iter().filter(|p| p.success).count(),
        2,
        "0xBC and 0xFD probes should succeed, 0x03 unconfigured should report structured error"
    );
    assert_eq!(report.packets.len(), 1);
    assert_eq!(report.stopped_reason, "disconnected");

    // Validate captured packet with protocol codec
    let codec = RawHidReportCodec::new(3, Some(0x03));
    let frame = codec.decode(&report.packets[0].bytes).unwrap();
    assert_eq!(frame.report_id, 0x03);
    assert_eq!(frame.payload, vec![0xE9, 0x00]);

    // Verify JSON round-trip
    let serialized = serde_json::to_string_pretty(&report).unwrap();
    assert!(serialized.contains("\"payload_all_zero\": true"));
    assert!(serialized.contains("\"hex\": \"03 E9 00\""));
}
