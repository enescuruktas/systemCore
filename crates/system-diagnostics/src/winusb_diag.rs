use serde::{Deserialize, Serialize};
use std::sync::atomic::AtomicBool;
use std::time::Duration;
use system_core::{
    DirectUsbTransport, Result, SystemCoreError, UsbInterfaceSettings, UsbPipeInfo, UsbSetupPacket,
};
use system_protocol::format_hex;

/// Generic request for a direct USB (WinUSB) diagnostic probe.
#[derive(Debug, Clone)]
pub struct DirectUsbProbeRequest {
    pub control_reads: Vec<(String, UsbSetupPacket)>,
    pub write_pipe: Option<(u8, Vec<u8>)>,
    pub read_pipe: Option<(u8, usize)>,
    pub timeout: Duration,
}

/// Outcome of a single EP0 control transfer.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DirectUsbControlOutcome {
    pub label: String,
    pub setup: UsbSetupPacket,
    pub ok: bool,
    pub transferred_bytes: usize,
    pub hex: String,
    pub bytes: Vec<u8>,
    pub error: Option<String>,
}

/// Outcome of an optional raw pipe write/read step.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DirectUsbPipeOutcome {
    pub pipe_id: u8,
    pub direction: String,
    pub ok: bool,
    pub timed_out: bool,
    pub transferred_bytes: usize,
    pub hex: String,
    pub bytes: Vec<u8>,
    pub error: Option<String>,
}

/// Structured report produced by a direct USB transport probe.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DirectUsbProbeReport {
    pub device_path: String,
    pub interface_settings: UsbInterfaceSettings,
    pub pipes: Vec<UsbPipeInfo>,
    pub control_outcomes: Vec<DirectUsbControlOutcome>,
    pub pipe_outcomes: Vec<DirectUsbPipeOutcome>,
}

/// Runs a generic direct USB probe against any [`DirectUsbTransport`] (WinUSB or mock).
pub fn run_direct_usb_probe_on_transport<T: DirectUsbTransport>(
    transport: &mut T,
    request: &DirectUsbProbeRequest,
    cancel: &AtomicBool,
) -> Result<DirectUsbProbeReport> {
    let interface_settings = transport.interface_settings()?;
    let pipes = transport.query_pipes()?;
    let mut control_outcomes = Vec::with_capacity(request.control_reads.len());

    for (label, setup) in &request.control_reads {
        let mut buf = vec![0u8; usize::from(setup.length)];
        match transport.control_transfer(*setup, &mut buf, request.timeout) {
            Ok(n) => {
                buf.truncate(n);
                control_outcomes.push(DirectUsbControlOutcome {
                    label: label.clone(),
                    setup: *setup,
                    ok: true,
                    transferred_bytes: n,
                    hex: format_hex(&buf),
                    bytes: buf,
                    error: None,
                });
            }
            Err(err) => {
                control_outcomes.push(DirectUsbControlOutcome {
                    label: label.clone(),
                    setup: *setup,
                    ok: false,
                    transferred_bytes: 0,
                    hex: String::new(),
                    bytes: Vec::new(),
                    error: Some(err.to_string()),
                });
            }
        }
    }

    let mut pipe_outcomes = Vec::new();
    if let Some((pipe_id, payload)) = &request.write_pipe {
        match transport.write_pipe(*pipe_id, payload, request.timeout, cancel) {
            Ok(n) => pipe_outcomes.push(DirectUsbPipeOutcome {
                pipe_id: *pipe_id,
                direction: "out".to_string(),
                ok: true,
                timed_out: false,
                transferred_bytes: n,
                hex: format_hex(&payload[..n.min(payload.len())]),
                bytes: payload[..n.min(payload.len())].to_vec(),
                error: None,
            }),
            Err(err) => pipe_outcomes.push(DirectUsbPipeOutcome {
                pipe_id: *pipe_id,
                direction: "out".to_string(),
                ok: false,
                timed_out: matches!(err, SystemCoreError::Timeout { .. }),
                transferred_bytes: 0,
                hex: String::new(),
                bytes: Vec::new(),
                error: Some(err.to_string()),
            }),
        }
    }

    if let Some((pipe_id, max_len)) = request.read_pipe {
        let mut buf = vec![0u8; max_len.max(1)];
        match transport.read_pipe(pipe_id, &mut buf, request.timeout, cancel) {
            Ok(Some(n)) => {
                buf.truncate(n);
                pipe_outcomes.push(DirectUsbPipeOutcome {
                    pipe_id,
                    direction: "in".to_string(),
                    ok: true,
                    timed_out: false,
                    transferred_bytes: n,
                    hex: format_hex(&buf),
                    bytes: buf,
                    error: None,
                });
            }
            Ok(None) => pipe_outcomes.push(DirectUsbPipeOutcome {
                pipe_id,
                direction: "in".to_string(),
                ok: true,
                timed_out: true,
                transferred_bytes: 0,
                hex: String::new(),
                bytes: Vec::new(),
                error: None,
            }),
            Err(err) => pipe_outcomes.push(DirectUsbPipeOutcome {
                pipe_id,
                direction: "in".to_string(),
                ok: false,
                timed_out: matches!(err, SystemCoreError::Timeout { .. }),
                transferred_bytes: 0,
                hex: String::new(),
                bytes: Vec::new(),
                error: Some(err.to_string()),
            }),
        }
    }

    Ok(DirectUsbProbeReport {
        device_path: transport.device_path().to_string(),
        interface_settings,
        pipes,
        control_outcomes,
        pipe_outcomes,
    })
}

/// Discovers and probes a WinUSB-bound interface on Windows.
#[cfg(windows)]
pub fn run_winusb_probe(
    vid: u16,
    pid: u16,
    mi: Option<u8>,
    interface_guid: Option<&str>,
    explicit_path: Option<&str>,
    request: &DirectUsbProbeRequest,
    cancel: &AtomicBool,
) -> Result<DirectUsbProbeReport> {
    let path = if let Some(p) = explicit_path {
        p.to_string()
    } else {
        let matches = system_transport::find_winusb_device_paths(vid, pid, mi, interface_guid)?;
        matches.into_iter().next().ok_or_else(|| {
            SystemCoreError::DeviceNotFound(format!(
                "No WinUSB device interface found for VID={vid:04X} PID={pid:04X} MI={mi:?}"
            ))
        })?
    };

    let mut transport = system_transport::WindowsWinUsbTransport::open(&path)?;
    run_direct_usb_probe_on_transport(&mut transport, request, cancel)
}

#[cfg(test)]
mod tests {
    use super::*;
    use system_core::UsbTransferType;
    use system_transport::{MockDirectUsbTransport, MockReadEvent};

    #[test]
    fn direct_usb_probe_reports_exact_control_transfers_and_pipe_timeout() {
        let mut mock = MockDirectUsbTransport::new(
            "mock://winusb/test",
            UsbInterfaceSettings {
                interface_number: 4,
                alternate_setting: 0,
                num_endpoints: 2,
                interface_class: 3,
                interface_subclass: 0,
                interface_protocol: 0,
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

        let setup_16 = UsbSetupPacket::hid_get_report(4, 1, 0xBC, 16);
        mock.set_control_response(
            setup_16.request_type,
            setup_16.request,
            setup_16.value,
            setup_16.index,
            vec![0x00; 16],
        );
        mock.push_pipe_read_event(MockReadEvent::Timeout);

        let req = DirectUsbProbeRequest {
            control_reads: vec![
                ("GET_REPORT(0xBC,16B)".to_string(), setup_16),
                (
                    "GET_REPORT(0x03,3B)".to_string(),
                    UsbSetupPacket::hid_get_report(4, 1, 0x03, 3),
                ),
            ],
            write_pipe: None,
            read_pipe: Some((0x82, 16)),
            timeout: Duration::from_millis(200),
        };

        let cancel = AtomicBool::new(false);
        let report = run_direct_usb_probe_on_transport(&mut mock, &req, &cancel).unwrap();
        assert_eq!(report.interface_settings.interface_number, 4);
        assert_eq!(report.pipes.len(), 2);
        assert!(report.control_outcomes[0].ok);
        assert_eq!(report.control_outcomes[0].transferred_bytes, 16);
        assert!(!report.control_outcomes[1].ok);
        assert_eq!(report.pipe_outcomes.len(), 1);
        assert!(report.pipe_outcomes[0].timed_out);
    }
}
