//! Structured logging, HID read-only diagnostics, timestamped packet capture,
//! and JSON diagnostic report export.

pub mod hid_diag;
pub mod logging;

pub use hid_diag::{
    DiagnosticExport, HidDescriptorReport, MonitorOptions, MonitorReport, PacketRecord,
    ReportIdGroup, ReportProbeOutcome, export_device_diagnostics, inspect_hid_descriptors,
    monitor_hid_device, monitor_transport,
};
pub use logging::init_logging;
