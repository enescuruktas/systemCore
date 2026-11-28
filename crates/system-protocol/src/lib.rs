//! Wire-level protocol parsing, USB HID 1.11 report descriptor decoding,
//! report length/ID validation, and Windows driver padding analysis.

pub mod hid_descriptor;
pub mod packet;

pub use hid_descriptor::{
    HidCollection, ParsedHidDescriptor, ReportField, ReportSummary, parse_hid_report_descriptor,
};
pub use packet::{
    HidReportFrame, RawHidReportCodec, WindowsBufferObservation, analyze_windows_report_bytes,
    format_hex,
};
