use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use system_core::traits::RawDescriptor;
use system_core::{DescriptorSource, HidInterfaceInfo, HidTransport, Result, SystemCoreError};

/// Scripted response event for deterministic `MockHidTransport` testing.
#[derive(Debug, Clone)]
pub enum MockReadEvent {
    Data(Vec<u8>),
    Timeout,
    Disconnected(String),
    AccessDenied(String),
}

/// Deterministic in-memory `HidTransport` implementation for protocol, timeout,
/// cancellation, and diagnostic pipeline tests.
///
/// NOTE: Passing tests with `MockHidTransport` verify software logic only and MUST NOT
/// be reported as real-hardware verification.
pub struct MockHidTransport {
    device_path: String,
    interface_info: HidInterfaceInfo,
    read_queue: VecDeque<MockReadEvent>,
    input_reports: BTreeMap<u8, Vec<u8>>,
    feature_reports: BTreeMap<u8, Vec<u8>>,
    written_reports: Vec<Vec<u8>>,
    written_feature_reports: Vec<Vec<u8>>,
    feature_write_results: VecDeque<Result<()>>,
    descriptor: Option<RawDescriptor>,
}

impl MockHidTransport {
    pub fn new(device_path: impl Into<String>, interface_info: HidInterfaceInfo) -> Self {
        Self {
            device_path: device_path.into(),
            interface_info,
            read_queue: VecDeque::new(),
            input_reports: BTreeMap::new(),
            feature_reports: BTreeMap::new(),
            written_reports: Vec::new(),
            written_feature_reports: Vec::new(),
            feature_write_results: VecDeque::new(),
            descriptor: None,
        }
    }

    pub fn push_read_event(&mut self, event: MockReadEvent) {
        self.read_queue.push_back(event);
    }

    pub fn set_input_report(&mut self, report_id: u8, bytes: Vec<u8>) {
        self.input_reports.insert(report_id, bytes);
    }

    pub fn set_feature_report(&mut self, report_id: u8, bytes: Vec<u8>) {
        self.feature_reports.insert(report_id, bytes);
    }

    pub fn set_descriptor(
        &mut self,
        bytes: Vec<u8>,
        source: DescriptorSource,
        note: impl Into<String>,
    ) {
        self.descriptor = Some(RawDescriptor {
            bytes,
            source,
            note: note.into(),
        });
    }

    pub fn written_reports(&self) -> &[Vec<u8>] {
        &self.written_reports
    }

    pub fn written_feature_reports(&self) -> &[Vec<u8>] {
        &self.written_feature_reports
    }

    pub fn push_feature_write_result(&mut self, result: Result<()>) {
        self.feature_write_results.push_back(result);
    }

    pub fn total_writes(&self) -> usize {
        self.written_reports.len() + self.written_feature_reports.len()
    }
}

impl HidTransport for MockHidTransport {
    fn device_path(&self) -> &str {
        &self.device_path
    }

    fn interface_info(&self) -> &HidInterfaceInfo {
        &self.interface_info
    }

    fn read_input_timeout(
        &mut self,
        _timeout: Duration,
        cancel: &AtomicBool,
    ) -> Result<Option<Vec<u8>>> {
        if cancel.load(Ordering::Relaxed) {
            return Err(SystemCoreError::Cancelled(
                "Mock HID read cancelled".to_string(),
            ));
        }

        match self.read_queue.pop_front() {
            Some(MockReadEvent::Data(bytes)) => Ok(Some(bytes)),
            Some(MockReadEvent::Timeout) | None => Ok(None),
            Some(MockReadEvent::Disconnected(msg)) => Err(SystemCoreError::Disconnected(msg)),
            Some(MockReadEvent::AccessDenied(msg)) => Err(SystemCoreError::AccessDenied(msg)),
        }
    }

    fn get_input_report(&mut self, report_id: u8, report_length: usize) -> Result<Vec<u8>> {
        let Some(data) = self.input_reports.get(&report_id) else {
            return Err(SystemCoreError::UnsupportedCapability {
                capability: format!("get_input_report(0x{report_id:02X})"),
                reason: "Report ID not configured in mock transport".to_string(),
            });
        };
        let mut out = data.clone();
        if report_length > 0 {
            out.resize(report_length, 0);
        }
        Ok(out)
    }

    fn get_feature_report(&mut self, report_id: u8, report_length: usize) -> Result<Vec<u8>> {
        let Some(data) = self.feature_reports.get(&report_id) else {
            return Err(SystemCoreError::UnsupportedCapability {
                capability: format!("get_feature_report(0x{report_id:02X})"),
                reason: "Feature Report ID not configured in mock transport".to_string(),
            });
        };
        let mut out = data.clone();
        if report_length > 0 {
            out.resize(report_length, 0);
        }
        Ok(out)
    }

    fn set_feature_report(&mut self, data: &[u8]) -> Result<()> {
        if data.is_empty() {
            return Err(SystemCoreError::InvalidArgument(
                "Feature report buffer must contain at least 1 byte (Report ID)".to_string(),
            ));
        }
        let expected = usize::from(self.interface_info.feature_report_byte_length);
        if expected > 0 && data.len() != expected {
            return Err(SystemCoreError::InvalidArgument(format!(
                "Mock feature report length mismatch: expected {expected} bytes, got {} bytes",
                data.len()
            )));
        }
        if let Some(scripted) = self.feature_write_results.pop_front() {
            scripted?;
        }
        self.written_feature_reports.push(data.to_vec());
        Ok(())
    }

    fn write_output_report(&mut self, data: &[u8]) -> Result<usize> {
        self.written_reports.push(data.to_vec());
        Ok(data.len())
    }

    fn read_descriptor(&mut self) -> Result<RawDescriptor> {
        self.descriptor
            .clone()
            .ok_or_else(|| SystemCoreError::UnsupportedCapability {
                capability: "hid_descriptor_read".to_string(),
                reason: "No descriptor configured in mock transport".to_string(),
            })
    }
}

/// Deterministic in-memory mock direct USB transport for testing exact-length control transfers,
/// pipe enumeration, timeouts, cancellation, and disconnect handling without physical hardware.
#[derive(Debug)]
pub struct MockDirectUsbTransport {
    device_path: String,
    settings: system_core::UsbInterfaceSettings,
    pipes: Vec<system_core::UsbPipeInfo>,
    control_responses: HashMap<(u8, u8, u16, u16), Vec<u8>>,
    pipe_read_queue: VecDeque<MockReadEvent>,
    written_pipes: Vec<(u8, Vec<u8>)>,
}

impl MockDirectUsbTransport {
    pub fn new(
        device_path: impl Into<String>,
        settings: system_core::UsbInterfaceSettings,
        pipes: Vec<system_core::UsbPipeInfo>,
    ) -> Self {
        Self {
            device_path: device_path.into(),
            settings,
            pipes,
            control_responses: HashMap::new(),
            pipe_read_queue: VecDeque::new(),
            written_pipes: Vec::new(),
        }
    }

    pub fn set_control_response(
        &mut self,
        request_type: u8,
        request: u8,
        value: u16,
        index: u16,
        payload: Vec<u8>,
    ) {
        self.control_responses
            .insert((request_type, request, value, index), payload);
    }

    pub fn push_pipe_read_event(&mut self, event: MockReadEvent) {
        self.pipe_read_queue.push_back(event);
    }

    pub fn written_pipes(&self) -> &[(u8, Vec<u8>)] {
        &self.written_pipes
    }
}

impl system_core::DirectUsbTransport for MockDirectUsbTransport {
    fn device_path(&self) -> &str {
        &self.device_path
    }

    fn interface_settings(&self) -> Result<system_core::UsbInterfaceSettings> {
        Ok(self.settings.clone())
    }

    fn query_pipes(&self) -> Result<Vec<system_core::UsbPipeInfo>> {
        Ok(self.pipes.clone())
    }

    fn control_transfer(
        &mut self,
        setup: system_core::UsbSetupPacket,
        buffer: &mut [u8],
        _timeout: Duration,
    ) -> Result<usize> {
        let req_len = usize::from(setup.length);
        if req_len > buffer.len() {
            return Err(SystemCoreError::InvalidArgument(format!(
                "Control transfer length ({req_len}) exceeds buffer ({})",
                buffer.len()
            )));
        }
        let key = (setup.request_type, setup.request, setup.value, setup.index);
        match self.control_responses.get(&key) {
            Some(payload) => {
                let copy_len = payload.len().min(req_len);
                buffer[..copy_len].copy_from_slice(&payload[..copy_len]);
                Ok(copy_len)
            }
            None => Err(SystemCoreError::UnsupportedCapability {
                capability: format!(
                    "ControlTransfer(0x{:02X},0x{:02X},0x{:04X},0x{:04X})",
                    setup.request_type, setup.request, setup.value, setup.index
                ),
                reason: "STALL (no mock response configured)".to_string(),
            }),
        }
    }

    fn read_pipe(
        &mut self,
        _pipe_id: u8,
        buffer: &mut [u8],
        _timeout: Duration,
        cancel: &AtomicBool,
    ) -> Result<Option<usize>> {
        if cancel.load(Ordering::Relaxed) {
            return Err(SystemCoreError::Cancelled("MockDirectUsbTransport".into()));
        }
        match self.pipe_read_queue.pop_front() {
            Some(MockReadEvent::Data(bytes)) => {
                let n = bytes.len().min(buffer.len());
                buffer[..n].copy_from_slice(&bytes[..n]);
                Ok(Some(n))
            }
            Some(MockReadEvent::Timeout) | None => Ok(None),
            Some(MockReadEvent::Disconnected(msg)) => Err(SystemCoreError::Disconnected(msg)),
            Some(MockReadEvent::AccessDenied(msg)) => Err(SystemCoreError::AccessDenied(msg)),
        }
    }

    fn write_pipe(
        &mut self,
        pipe_id: u8,
        data: &[u8],
        _timeout: Duration,
        cancel: &AtomicBool,
    ) -> Result<usize> {
        if cancel.load(Ordering::Relaxed) {
            return Err(SystemCoreError::Cancelled("MockDirectUsbTransport".into()));
        }
        self.written_pipes.push((pipe_id, data.to_vec()));
        Ok(data.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use system_core::ProtocolCodec;
    use system_protocol::{RawHidReportCodec, parse_hid_report_descriptor};

    #[test]
    fn mock_transport_handles_timeout_disconnect_cancel_and_protocol_decode() {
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

        let mut pkt = vec![0u8; 16];
        pkt[0] = 0xBC;
        pkt[1] = 0x55;
        mock.push_read_event(MockReadEvent::Timeout);
        mock.push_read_event(MockReadEvent::Data(pkt.clone()));
        mock.push_read_event(MockReadEvent::Disconnected("USB unplugged".into()));

        let cancel = AtomicBool::new(false);
        assert_eq!(
            mock.read_input_timeout(Duration::from_millis(50), &cancel)
                .unwrap(),
            None
        );

        let received = mock
            .read_input_timeout(Duration::from_millis(50), &cancel)
            .unwrap()
            .unwrap();
        let codec = RawHidReportCodec::new(16, Some(0xBC));
        let frame = codec.decode(&received).unwrap();
        assert_eq!(frame.report_id, 0xBC);
        assert_eq!(frame.payload[0], 0x55);

        let err = mock
            .read_input_timeout(Duration::from_millis(50), &cancel)
            .unwrap_err();
        assert!(matches!(err, SystemCoreError::Disconnected(_)));

        cancel.store(true, Ordering::Relaxed);
        let cancel_err = mock
            .read_input_timeout(Duration::from_millis(50), &cancel)
            .unwrap_err();
        assert!(matches!(cancel_err, SystemCoreError::Cancelled(_)));
    }

    #[test]
    fn mock_transport_descriptor_roundtrip() {
        let mut mock = MockHidTransport::new("mock://ultima/if3", HidInterfaceInfo::default());
        let ultima_if3 = vec![
            0x06, 0x02, 0xFF, 0x09, 0x02, 0xA1, 0x01, 0x09, 0x03, 0x15, 0x00, 0x26, 0xFF, 0x00,
            0x75, 0x08, 0x95, 0x40, 0x81, 0x00, 0x09, 0x04, 0x15, 0x00, 0x26, 0xFF, 0x00, 0x75,
            0x08, 0x95, 0x40, 0x91, 0x00, 0xC0,
        ];
        mock.set_descriptor(
            ultima_if3,
            DescriptorSource::WindowsHidApiReconstructed,
            "Mocked ULTIMA IF3 descriptor",
        );

        let raw = mock.read_descriptor().unwrap();
        assert_eq!(raw.source, DescriptorSource::WindowsHidApiReconstructed);
        let parsed = parse_hid_report_descriptor(&raw.bytes).unwrap();
        assert_eq!(parsed.top_level_usage_page, Some(0xFF02));
        assert_eq!(parsed.input_reports[0].windows_buffer_length, 65);
    }

    #[test]
    fn mock_direct_usb_transport_handles_exact_control_pipes_timeout_and_cancel() {
        use system_core::{
            DirectUsbTransport, UsbInterfaceSettings, UsbPipeInfo, UsbSetupPacket, UsbTransferType,
        };

        let mut usb = MockDirectUsbTransport::new(
            "mock://winusb/mi_04",
            UsbInterfaceSettings {
                interface_number: 4,
                alternate_setting: 0,
                num_endpoints: 2,
                interface_class: 0x03,
                interface_subclass: 0x00,
                interface_protocol: 0x00,
            },
            vec![
                UsbPipeInfo {
                    pipe_id: 0x82,
                    pipe_type: UsbTransferType::Interrupt,
                    max_packet_size: 16,
                    interval: 1,
                },
                UsbPipeInfo {
                    pipe_id: 0x02,
                    pipe_type: UsbTransferType::Interrupt,
                    max_packet_size: 16,
                    interval: 1,
                },
            ],
        );

        let setup_bc = UsbSetupPacket::hid_get_report(4, 1, 0xBC, 16);
        usb.set_control_response(
            setup_bc.request_type,
            setup_bc.request,
            setup_bc.value,
            setup_bc.index,
            vec![0xBC; 16],
        );

        let mut buf = vec![0u8; 16];
        let n = usb
            .control_transfer(setup_bc, &mut buf, Duration::from_millis(200))
            .unwrap();
        assert_eq!(n, 16);
        assert_eq!(buf[0], 0xBC);

        // Unconfigured control transfer returns STALL / UnsupportedCapability.
        let setup_03 = UsbSetupPacket::hid_get_report(4, 1, 0x03, 3);
        let err = usb
            .control_transfer(setup_03, &mut buf, Duration::from_millis(200))
            .unwrap_err();
        assert!(matches!(err, SystemCoreError::UnsupportedCapability { .. }));

        // Pipe read/write + timeout + cancellation.
        let cancel = AtomicBool::new(false);
        assert_eq!(
            usb.write_pipe(0x02, &[0x01, 0x02], Duration::from_millis(100), &cancel)
                .unwrap(),
            2
        );
        assert_eq!(usb.written_pipes().len(), 1);

        usb.push_pipe_read_event(MockReadEvent::Timeout);
        usb.push_pipe_read_event(MockReadEvent::Data(vec![0xAA, 0xBB]));
        let mut rbuf = [0u8; 16];
        assert_eq!(
            usb.read_pipe(0x82, &mut rbuf, Duration::from_millis(50), &cancel)
                .unwrap(),
            None
        );
        assert_eq!(
            usb.read_pipe(0x82, &mut rbuf, Duration::from_millis(50), &cancel)
                .unwrap(),
            Some(2)
        );
        assert_eq!(&rbuf[..2], &[0xAA, 0xBB]);

        cancel.store(true, Ordering::Relaxed);
        assert!(matches!(
            usb.read_pipe(0x82, &mut rbuf, Duration::from_millis(50), &cancel)
                .unwrap_err(),
            SystemCoreError::Cancelled(_)
        ));
    }

    #[test]
    fn mock_hid_transport_validates_and_records_set_feature_report() {
        let mut mock = MockHidTransport::new(
            "mock://aula/col06",
            HidInterfaceInfo {
                usage_page: 0xFF00,
                usage: 0x0001,
                interface_number: Some(1),
                input_report_byte_length: 8,
                output_report_byte_length: 0,
                feature_report_byte_length: 520,
                ..Default::default()
            },
        );

        assert!(matches!(
            HidTransport::set_feature_report(&mut mock, &[]).unwrap_err(),
            SystemCoreError::InvalidArgument(_)
        ));
        assert!(matches!(
            HidTransport::set_feature_report(&mut mock, &[0x06, 0x01]).unwrap_err(),
            SystemCoreError::InvalidArgument(_)
        ));

        let mut valid = vec![0u8; 520];
        valid[0] = 0x06;
        HidTransport::set_feature_report(&mut mock, &valid).unwrap();
        assert_eq!(mock.written_feature_reports().len(), 1);
        assert_eq!(mock.written_feature_reports()[0].len(), 520);

        mock.push_feature_write_result(Err(SystemCoreError::Disconnected(
            "Unplugged during SetFeature".to_string(),
        )));
        assert!(matches!(
            HidTransport::set_feature_report(&mut mock, &valid).unwrap_err(),
            SystemCoreError::Disconnected(_)
        ));
    }
}
