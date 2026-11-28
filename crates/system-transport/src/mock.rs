use std::collections::{BTreeMap, VecDeque};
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
}
