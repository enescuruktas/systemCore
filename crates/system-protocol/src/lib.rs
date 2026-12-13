//! Wire-level protocol parsing, USB HID 1.11 report descriptor decoding,
//! report length/ID validation, and Windows driver padding analysis.

pub mod hid_descriptor;
pub mod hidpp20;
pub mod packet;
pub mod research;
pub mod usb_descriptor;
pub mod usbpcap;

pub use hid_descriptor::{
    HidCollection, ParsedHidDescriptor, ReportField, ReportSummary, parse_hid_report_descriptor,
};
pub use packet::{
    HidReportFrame, RawHidReportCodec, WindowsBufferObservation, analyze_windows_report_bytes,
    format_hex,
};
pub use research::{
    ByteDelta, BytePositionStat, CaptureDiffReport, ChecksumCandidate, PacketAnalysisReport,
    RequestResponsePair, ResearchPacket, ResearchSession, TransferDirection, analyze_session,
    compare_sessions, crc8_maxim, crc8_smbus, crc16_ccitt_false, crc16_modbus,
    make_research_packet, parse_hex_bytes,
};
pub use usb_descriptor::{
    decode_endpoint_bytes, parse_usb_configuration_descriptor, usb_class_name,
};
pub use usbpcap::{
    ExtractedWireHidDescriptor, LINKTYPE_USBPCAP, NativeUsbPcapDissection, UsbControlSetup,
    UsbPcapFrame, dissect_usbpcap_bytes, is_usbpcap_pcap, parse_usbpcap_frames,
};
