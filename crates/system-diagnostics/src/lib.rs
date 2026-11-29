//! Structured logging, HID read-only diagnostics, timestamped packet capture,
//! and JSON diagnostic report export.

pub mod hid_diag;
pub mod logging;
pub mod research;
pub mod winusb_diag;

pub use hid_diag::{
    DiagnosticExport, HidDescriptorReport, MonitorOptions, MonitorReport, PacketRecord,
    ReportIdGroup, ReportProbeOutcome, export_device_diagnostics, inspect_hid_descriptors,
    monitor_hid_device, monitor_transport,
};
pub use logging::init_logging;
pub use research::{
    CaptureToolsStatus, ControlledProbeReport, ControlledProbeStep, HidWireVsHidApiComparison,
    PcapDissectionReport, PcapWireHidDescriptor, ProbeStepKind, compare_usb_wire_vs_hidapi,
    detect_capture_tools, dissect_usbpcap_via_tshark, import_usbpcap_via_tshark,
    load_research_session, parse_tshark_control_tsv, parse_tshark_tsv_output,
    resolve_pcap_addresses_for_vid_pid, run_controlled_probe_for_device,
    run_controlled_probe_on_transport, save_research_session,
};
#[cfg(windows)]
pub use winusb_diag::run_winusb_probe;
pub use winusb_diag::{
    DirectUsbControlOutcome, DirectUsbPipeOutcome, DirectUsbProbeReport, DirectUsbProbeRequest,
    run_direct_usb_probe_on_transport,
};
