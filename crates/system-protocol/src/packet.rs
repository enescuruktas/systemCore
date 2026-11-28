use serde::{Deserialize, Serialize};
use system_core::{HidReportKind, ProtocolCodec, Result, SystemCoreError};

/// Decoded raw HID report frame with explicit report ID separation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HidReportFrame {
    pub report_id: u8,
    pub payload: Vec<u8>,
}

/// Validates and frames Windows-style HID buffers (`[report_id, payload...]`).
#[derive(Debug, Clone, Copy)]
pub struct RawHidReportCodec {
    pub expected_total_length: usize,
    pub expected_report_id: Option<u8>,
}

impl RawHidReportCodec {
    pub const fn new(expected_total_length: usize, expected_report_id: Option<u8>) -> Self {
        Self {
            expected_total_length,
            expected_report_id,
        }
    }
}

impl ProtocolCodec for RawHidReportCodec {
    type Frame = HidReportFrame;

    fn decode(&self, raw: &[u8]) -> Result<Self::Frame> {
        if raw.is_empty() {
            return Err(SystemCoreError::ProtocolError(
                "HID report buffer is empty (missing leading Report ID byte)".to_string(),
            ));
        }

        if self.expected_total_length > 0 && raw.len() != self.expected_total_length {
            return Err(SystemCoreError::ProtocolError(format!(
                "HID report length mismatch: expected {} bytes, got {} bytes",
                self.expected_total_length,
                raw.len()
            )));
        }

        let report_id = raw[0];
        if let Some(expected_id) = self.expected_report_id
            && report_id != expected_id
        {
            return Err(SystemCoreError::ProtocolError(format!(
                "HID Report ID mismatch: expected 0x{expected_id:02X}, got 0x{report_id:02X}"
            )));
        }

        Ok(HidReportFrame {
            report_id,
            payload: raw[1..].to_vec(),
        })
    }

    fn encode(&self, frame: &Self::Frame) -> Result<Vec<u8>> {
        if let Some(expected_id) = self.expected_report_id
            && frame.report_id != expected_id
        {
            return Err(SystemCoreError::ProtocolError(format!(
                "Cannot encode HID report: expected Report ID 0x{expected_id:02X}, got 0x{:02X}",
                frame.report_id
            )));
        }

        let mut buf = Vec::with_capacity(1 + frame.payload.len());
        buf.push(frame.report_id);
        buf.extend_from_slice(&frame.payload);

        if self.expected_total_length > 0 {
            if buf.len() > self.expected_total_length {
                return Err(SystemCoreError::ProtocolError(format!(
                    "HID report payload exceeds expected total length {} (got {})",
                    self.expected_total_length,
                    buf.len()
                )));
            }
            // Pad explicitly to Windows report byte length if caller provided shorter payload
            buf.resize(self.expected_total_length, 0x00);
        }

        Ok(buf)
    }
}

/// Diagnostic observations about Windows HID buffer conventions and padding.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowsBufferObservation {
    pub report_id: u8,
    pub total_length: usize,
    pub payload_length: usize,
    pub payload_all_zero: bool,
    pub trailing_zero_bytes: usize,
    pub notes: Vec<String>,
}

/// Inspects a Windows HID buffer to distinguish genuine payload data from
/// Windows-imposed Report ID prefixes or zero-padded / unpopulated buffers.
pub fn analyze_windows_report_bytes(
    raw: &[u8],
    kind: HidReportKind,
    expected_length: usize,
    uses_explicit_report_ids: bool,
) -> WindowsBufferObservation {
    let report_id = raw.first().copied().unwrap_or(0);
    let payload = if raw.len() > 1 { &raw[1..] } else { &[] };
    let payload_all_zero = payload.iter().all(|&b| b == 0);
    let trailing_zero_bytes = payload.iter().rev().take_while(|&&b| b == 0).count();

    let mut notes = Vec::new();
    if !uses_explicit_report_ids && report_id == 0x00 {
        notes.push(
            "Byte 0 is 0x00 synthetic Windows Report ID prefix (not transmitted on USB wire for single-report interfaces)."
                .to_string(),
        );
    }
    if expected_length > 0 && raw.len() != expected_length {
        notes.push(format!(
            "Observed {kind:?} buffer length ({}) differs from declared Windows buffer length ({expected_length}).",
            raw.len()
        ));
    }
    if payload_all_zero && !payload.is_empty() {
        notes.push(
            "Payload is entirely 0x00; may represent an unpopulated/cached Windows driver buffer rather than active hardware telemetry."
                .to_string(),
        );
    }

    WindowsBufferObservation {
        report_id,
        total_length: raw.len(),
        payload_length: payload.len(),
        payload_all_zero,
        trailing_zero_bytes,
        notes,
    }
}

/// Formats bytes as uppercase space-separated hexadecimal (`06 02 FF ...`).
pub fn format_hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_report_id_and_length_in_codec() {
        let codec = RawHidReportCodec::new(16, Some(0xBC));
        let mut raw = vec![0u8; 16];
        raw[0] = 0xBC;
        raw[1] = 0x42;

        let frame = codec.decode(&raw).unwrap();
        assert_eq!(frame.report_id, 0xBC);
        assert_eq!(frame.payload.len(), 15);
        assert_eq!(frame.payload[0], 0x42);

        // Wrong report ID
        raw[0] = 0xFD;
        assert!(codec.decode(&raw).is_err());

        // Wrong length
        assert!(codec.decode(&[0xBC, 0x01, 0x02]).is_err());

        // Encode pads safely to expected length
        let encoded = codec
            .encode(&HidReportFrame {
                report_id: 0xBC,
                payload: vec![0x01, 0x02],
            })
            .unwrap();
        assert_eq!(encoded.len(), 16);
        assert_eq!(encoded[0], 0xBC);
        assert_eq!(encoded[1], 0x01);
        assert_eq!(encoded[15], 0x00);
    }

    #[test]
    fn flags_windows_synthetic_report_id_and_all_zero_buffers() {
        let buf = vec![0u8; 65];
        let obs = analyze_windows_report_bytes(&buf, HidReportKind::Input, 65, false);
        assert_eq!(obs.report_id, 0x00);
        assert!(obs.payload_all_zero);
        assert_eq!(obs.trailing_zero_bytes, 64);
        assert!(obs.notes.len() >= 2);
    }
}
