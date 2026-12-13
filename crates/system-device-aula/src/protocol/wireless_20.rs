//! Pure offline parser and fragment reassembler for the candidate AULA 20-byte
//! wireless HID framing (Report ID `0x13`, `FF02:0002`, Input 20B / Output 20B).
//!
//! Attribution: Candidate framing derived from MIT-licensed `whiskey00/lumen75`
//! and `bakiakyol/aula-f75-hub`.
//!
//! SAFETY BOUNDARY: Offline research parsing ONLY. Does NOT authorize live Bluetooth
//! or 2.4 GHz writes on AULA F87 Pro without independent model/mode command evidence.

use std::collections::BTreeMap;
use system_core::{Result, SystemCoreError};

pub const WIRELESS_REPORT_ID: u8 = 0x13;
pub const WIRELESS_PACKET_LEN: usize = 20;
pub const WIRELESS_MAX_CHUNK_PAYLOAD: usize = 14;
pub const WIRELESS_VENDOR_USAGE_PAGE: u16 = 0xFF02;
pub const WIRELESS_VENDOR_USAGE: u16 = 0x0002;

/// Parsed single 20-byte candidate wireless fragment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WirelessFragment {
    pub report_id: u8,
    pub command_type: u8,
    pub total_chunks: u8,
    pub chunk_index: u8,
    pub payload_len: u8,
    pub payload: Vec<u8>,
    pub checksum: u8,
}

impl WirelessFragment {
    /// Computes the 8-bit arithmetic sum checksum over bytes `0..19`.
    #[must_use]
    pub fn compute_checksum(packet: &[u8; WIRELESS_PACKET_LEN]) -> u8 {
        packet[..19].iter().fold(0u8, |acc, &b| acc.wrapping_add(b))
    }

    /// Parses and validates a 20-byte `0x13` wireless HID fragment.
    /// Explicitly rejects 520-byte wired Feature frames, wrong report IDs, bad checksums,
    /// invalid chunk indices, and oversized payload lengths (`> 14`).
    pub fn parse(raw: &[u8]) -> Result<Self> {
        if raw.len() != WIRELESS_PACKET_LEN {
            return Err(SystemCoreError::ProtocolError(format!(
                "Wireless fragment must be exactly {WIRELESS_PACKET_LEN} bytes (got {}; wired 520B frames are incompatible)",
                raw.len()
            )));
        }
        if raw[0] != WIRELESS_REPORT_ID {
            return Err(SystemCoreError::ProtocolError(format!(
                "Unexpected wireless report ID 0x{:02X} (expected 0x{WIRELESS_REPORT_ID:02X})",
                raw[0]
            )));
        }
        let arr: [u8; WIRELESS_PACKET_LEN] = raw.try_into().map_err(|_| {
            SystemCoreError::ProtocolError("Invalid wireless packet slice length".to_string())
        })?;
        let expected_sum = Self::compute_checksum(&arr);
        if arr[19] != expected_sum {
            return Err(SystemCoreError::ProtocolError(format!(
                "Wireless checksum mismatch: expected 0x{expected_sum:02X}, got 0x{:02X}",
                arr[19]
            )));
        }

        let command_type = arr[1];
        let total_chunks = arr[2];
        let chunk_index = arr[3];
        let payload_len = arr[4];

        if total_chunks == 0 || chunk_index >= total_chunks {
            return Err(SystemCoreError::ProtocolError(format!(
                "Invalid wireless chunk index {chunk_index}/{total_chunks}"
            )));
        }
        if usize::from(payload_len) > WIRELESS_MAX_CHUNK_PAYLOAD {
            return Err(SystemCoreError::ProtocolError(format!(
                "Wireless chunk payload length {payload_len} exceeds max {WIRELESS_MAX_CHUNK_PAYLOAD}"
            )));
        }

        let end = 5 + usize::from(payload_len);
        Ok(Self {
            report_id: arr[0],
            command_type,
            total_chunks,
            chunk_index,
            payload_len,
            payload: arr[5..end].to_vec(),
            checksum: arr[19],
        })
    }

    /// Encodes a test/synthetic 20-byte fragment with valid 8-bit checksum.
    #[must_use]
    pub fn encode(
        command_type: u8,
        total_chunks: u8,
        chunk_index: u8,
        payload: &[u8],
    ) -> [u8; WIRELESS_PACKET_LEN] {
        let mut buf = [0u8; WIRELESS_PACKET_LEN];
        buf[0] = WIRELESS_REPORT_ID;
        buf[1] = command_type;
        buf[2] = total_chunks;
        buf[3] = chunk_index;
        let len = payload.len().min(WIRELESS_MAX_CHUNK_PAYLOAD);
        buf[4] = len as u8;
        buf[5..5 + len].copy_from_slice(&payload[..len]);
        buf[19] = Self::compute_checksum(&buf);
        buf
    }
}

/// Stateful reassembler that rejects missing, duplicate, conflicting, or out-of-order fragments.
#[derive(Debug, Default)]
pub struct WirelessFragmentReassembler {
    command_type: Option<u8>,
    expected_total: Option<u8>,
    chunks: BTreeMap<u8, Vec<u8>>,
}

impl WirelessFragmentReassembler {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, fragment: WirelessFragment) -> Result<Option<Vec<u8>>> {
        if let Some(cmd) = self.command_type {
            if cmd != fragment.command_type {
                return Err(SystemCoreError::ProtocolError(format!(
                    "Conflicting wireless command_type 0x{:02X} (expected 0x{cmd:02X})",
                    fragment.command_type
                )));
            }
        } else {
            self.command_type = Some(fragment.command_type);
        }

        if let Some(tot) = self.expected_total {
            if tot != fragment.total_chunks {
                return Err(SystemCoreError::ProtocolError(format!(
                    "Conflicting total_chunks {} (expected {tot})",
                    fragment.total_chunks
                )));
            }
        } else {
            self.expected_total = Some(fragment.total_chunks);
        }

        if let Some(existing) = self.chunks.get(&fragment.chunk_index) {
            if existing == &fragment.payload {
                return Err(SystemCoreError::ProtocolError(format!(
                    "Duplicate wireless fragment index {}",
                    fragment.chunk_index
                )));
            } else {
                return Err(SystemCoreError::ProtocolError(format!(
                    "Conflicting duplicate wireless fragment index {}",
                    fragment.chunk_index
                )));
            }
        }

        self.chunks.insert(fragment.chunk_index, fragment.payload);
        let total = self.expected_total.unwrap_or(0);
        if self.chunks.len() == usize::from(total) {
            let mut assembled = Vec::new();
            for idx in 0..total {
                let part = self.chunks.get(&idx).ok_or_else(|| {
                    SystemCoreError::ProtocolError(format!("Missing wireless fragment {idx}"))
                })?;
                assembled.extend_from_slice(part);
            }
            Ok(Some(assembled))
        } else {
            Ok(None)
        }
    }

    pub fn finalize(&self) -> Result<Vec<u8>> {
        let total = self.expected_total.ok_or_else(|| {
            SystemCoreError::ProtocolError("No wireless fragments received".to_string())
        })?;
        let mut assembled = Vec::new();
        for idx in 0..total {
            let part = self.chunks.get(&idx).ok_or_else(|| {
                SystemCoreError::ProtocolError(format!(
                    "Incomplete wireless message: missing fragment {idx}/{total}"
                ))
            })?;
            assembled.extend_from_slice(part);
        }
        Ok(assembled)
    }
}
