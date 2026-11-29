use crate::packet::{WindowsBufferObservation, format_hex};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use system_core::telemetry::current_utc_rfc3339;
use system_core::{Result, SystemCoreError};

/// Packet transfer direction for USB/HID protocol research.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransferDirection {
    HostToDevice,
    DeviceToHost,
    Unknown,
}

/// Raw packet captured from HID, USBPcap/TShark, or controlled protocol probing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResearchPacket {
    pub seq: u64,
    pub timestamp_utc: String,
    pub elapsed_ms: u64,
    pub direction: TransferDirection,
    pub bus: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub interface_number: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub endpoint: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub report_id: Option<u8>,
    pub length: usize,
    pub hex: String,
    pub bytes: Vec<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub correlation_id: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub windows_observation: Option<WindowsBufferObservation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// Persistent, reloadable protocol research session (JSON, hex, and binary exportable).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResearchSession {
    pub schema_version: String,
    pub session_id: String,
    pub created_at_utc: String,
    pub source: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_vid: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_pid: Option<u16>,
    pub notes: Vec<String>,
    pub packets: Vec<ResearchPacket>,
}

impl ResearchSession {
    pub fn new(
        session_id: impl Into<String>,
        source: impl Into<String>,
        target_vid: Option<u16>,
        target_pid: Option<u16>,
    ) -> Self {
        Self {
            schema_version: "2.0.0".to_string(),
            session_id: session_id.into(),
            created_at_utc: current_utc_rfc3339(),
            source: source.into(),
            target_vid,
            target_pid,
            notes: Vec::new(),
            packets: Vec::new(),
        }
    }

    /// Exports all captured packets in a human-readable timestamped hexadecimal log format.
    pub fn export_hex_text(&self) -> String {
        let mut out = String::new();
        out.push_str(&format!(
            "# SystemCore Research Session: {} (source={})\n",
            self.session_id, self.source
        ));
        for p in &self.packets {
            let dir = match p.direction {
                TransferDirection::HostToDevice => "OUT",
                TransferDirection::DeviceToHost => "IN ",
                TransferDirection::Unknown => "UNK",
            };
            let ep = p
                .endpoint
                .map(|e| format!("EP=0x{e:02X}"))
                .unwrap_or_else(|| "EP=----".to_string());
            let rid = p
                .report_id
                .map(|r| format!("ID=0x{r:02X}"))
                .unwrap_or_else(|| "ID=--".to_string());
            out.push_str(&format!(
                "#{:04} [{} +{:>6}ms] {} {} {} len={:>3} : {}\n",
                p.seq, p.timestamp_utc, p.elapsed_ms, dir, ep, rid, p.length, p.hex
            ));
        }
        out
    }

    /// Exports captured raw payloads in a compact deterministic binary framing format:
    /// `b"SYSC" | version(u16 LE = 1) | count(u32 LE) | [seq(u64 LE) | elapsed_ms(u64 LE) | dir(u8) | ep(u8) | rid(u8) | len(u32 LE) | bytes...]`
    pub fn export_binary(&self) -> Vec<u8> {
        let mut buf = Vec::new();
        buf.extend_from_slice(b"SYSC");
        buf.extend_from_slice(&1u16.to_le_bytes());
        buf.extend_from_slice(&(self.packets.len() as u32).to_le_bytes());
        for p in &self.packets {
            buf.extend_from_slice(&p.seq.to_le_bytes());
            buf.extend_from_slice(&p.elapsed_ms.to_le_bytes());
            let dir_byte = match p.direction {
                TransferDirection::HostToDevice => 1u8,
                TransferDirection::DeviceToHost => 2u8,
                TransferDirection::Unknown => 0u8,
            };
            buf.push(dir_byte);
            buf.push(p.endpoint.unwrap_or(0xFF));
            buf.push(p.report_id.unwrap_or(0xFF));
            buf.extend_from_slice(&(p.bytes.len() as u32).to_le_bytes());
            buf.extend_from_slice(&p.bytes);
        }
        buf
    }
}

/// Per-offset byte & bit variability statistics across a set of packets.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BytePositionStat {
    pub offset: usize,
    pub sample_count: usize,
    pub is_constant: bool,
    pub min: u8,
    pub max: u8,
    pub distinct_values: usize,
    /// Bitmask of bits that changed at least once across samples (`0x00` = constant).
    pub bit_change_mask: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub constant_value: Option<u8>,
}

/// Candidate checksum / CRC algorithm match summary over captured payloads.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChecksumCandidate {
    pub algorithm: String,
    pub checksum_byte_length: usize,
    pub matched_packets: usize,
    pub evaluated_packets: usize,
    pub note: String,
}

/// Correlated Host-to-Device request and Device-to-Host response pair.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RequestResponsePair {
    pub request_seq: u64,
    pub response_seq: u64,
    pub latency_ms: u64,
    pub interface_number: Option<i32>,
    pub request_hex: String,
    pub response_hex: String,
}

/// Comprehensive statistical and structural analysis of a `ResearchSession`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PacketAnalysisReport {
    pub session_id: String,
    pub total_packets: usize,
    pub direction_counts: BTreeMap<String, usize>,
    pub length_histogram: BTreeMap<usize, usize>,
    pub report_id_counts: BTreeMap<String, usize>,
    pub top_2byte_headers: Vec<(String, usize)>,
    pub constant_byte_offsets: Vec<usize>,
    pub variable_byte_offsets: Vec<usize>,
    pub byte_stats: Vec<BytePositionStat>,
    pub checksum_candidates: Vec<ChecksumCandidate>,
    pub correlated_pairs: Vec<RequestResponsePair>,
    pub notes: Vec<String>,
}

/// Single byte offset difference discovered between a baseline and target capture.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ByteDelta {
    pub offset: usize,
    pub baseline_values: Vec<u8>,
    pub target_values: Vec<u8>,
    pub changed_bit_mask: u8,
}

/// Structured comparison between two research sessions (e.g., idle vs charging or disconnected vs connected).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaptureDiffReport {
    pub baseline_session_id: String,
    pub target_session_id: String,
    pub baseline_packet_count: usize,
    pub target_packet_count: usize,
    pub only_in_baseline_headers: Vec<String>,
    pub only_in_target_headers: Vec<String>,
    pub byte_deltas: Vec<ByteDelta>,
    pub summary: String,
}

/// Analyzes raw packet lengths, headers, constant/variable byte & bit masks,
/// request-response correlation, and candidate checksum/CRC algorithms.
pub fn analyze_session(session: &ResearchSession, max_correlation_ms: u64) -> PacketAnalysisReport {
    let mut direction_counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut length_histogram: BTreeMap<usize, usize> = BTreeMap::new();
    let mut report_id_counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut header_counts: BTreeMap<String, usize> = BTreeMap::new();

    let max_len = session
        .packets
        .iter()
        .map(|p| p.bytes.len())
        .max()
        .unwrap_or(0);

    for p in &session.packets {
        let dir_key = format!("{:?}", p.direction);
        *direction_counts.entry(dir_key).or_insert(0) += 1;
        *length_histogram.entry(p.bytes.len()).or_insert(0) += 1;
        if let Some(rid) = p.report_id {
            *report_id_counts.entry(format!("0x{rid:02X}")).or_insert(0) += 1;
        }
        if p.bytes.len() >= 2 {
            let hdr = format!("{:02X} {:02X}", p.bytes[0], p.bytes[1]);
            *header_counts.entry(hdr).or_insert(0) += 1;
        }
    }

    let mut top_2byte_headers: Vec<(String, usize)> = header_counts.into_iter().collect();
    top_2byte_headers.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    top_2byte_headers.truncate(12);

    let mut byte_stats = Vec::with_capacity(max_len);
    let mut constant_byte_offsets = Vec::new();
    let mut variable_byte_offsets = Vec::new();

    for offset in 0..max_len {
        let mut values = BTreeSet::new();
        let mut first: Option<u8> = None;
        let mut bit_diff = 0u8;
        let mut count = 0usize;

        for p in &session.packets {
            if let Some(&b) = p.bytes.get(offset) {
                count += 1;
                values.insert(b);
                if let Some(f) = first {
                    bit_diff |= f ^ b;
                } else {
                    first = Some(b);
                }
            }
        }

        if count > 0 {
            let min = values.iter().next().copied().unwrap_or(0);
            let max = values.iter().next_back().copied().unwrap_or(0);
            let is_constant = values.len() == 1;
            if is_constant {
                constant_byte_offsets.push(offset);
            } else {
                variable_byte_offsets.push(offset);
            }
            byte_stats.push(BytePositionStat {
                offset,
                sample_count: count,
                is_constant,
                min,
                max,
                distinct_values: values.len(),
                bit_change_mask: bit_diff,
                constant_value: if is_constant { first } else { None },
            });
        }
    }

    let checksum_candidates = evaluate_checksum_candidates(&session.packets);
    let correlated_pairs = correlate_request_responses(&session.packets, max_correlation_ms);

    let mut notes = Vec::new();
    if session.packets.is_empty() {
        notes.push("Session contains 0 packets.".to_string());
    } else if session.packets.len() == 1 {
        notes.push(
            "Only 1 packet captured; constant vs. variable byte analysis requires >= 2 packets."
                .to_string(),
        );
    }

    PacketAnalysisReport {
        session_id: session.session_id.clone(),
        total_packets: session.packets.len(),
        direction_counts,
        length_histogram,
        report_id_counts,
        top_2byte_headers,
        constant_byte_offsets,
        variable_byte_offsets,
        byte_stats,
        checksum_candidates,
        correlated_pairs,
        notes,
    }
}

/// Automatically compares two research sessions to highlight new headers and byte/bit deltas.
pub fn compare_sessions(baseline: &ResearchSession, target: &ResearchSession) -> CaptureDiffReport {
    let base_headers: BTreeSet<String> = baseline
        .packets
        .iter()
        .filter(|p| p.bytes.len() >= 2)
        .map(|p| format!("{:02X} {:02X}", p.bytes[0], p.bytes[1]))
        .collect();
    let targ_headers: BTreeSet<String> = target
        .packets
        .iter()
        .filter(|p| p.bytes.len() >= 2)
        .map(|p| format!("{:02X} {:02X}", p.bytes[0], p.bytes[1]))
        .collect();

    let only_in_baseline_headers: Vec<String> =
        base_headers.difference(&targ_headers).cloned().collect();
    let only_in_target_headers: Vec<String> =
        targ_headers.difference(&base_headers).cloned().collect();

    let max_len = baseline
        .packets
        .iter()
        .chain(target.packets.iter())
        .map(|p| p.bytes.len())
        .max()
        .unwrap_or(0);

    let mut byte_deltas = Vec::new();
    for offset in 0..max_len {
        let base_vals: BTreeSet<u8> = baseline
            .packets
            .iter()
            .filter_map(|p| p.bytes.get(offset).copied())
            .collect();
        let targ_vals: BTreeSet<u8> = target
            .packets
            .iter()
            .filter_map(|p| p.bytes.get(offset).copied())
            .collect();

        if base_vals != targ_vals {
            let mut changed_bits = 0u8;
            for &b in &base_vals {
                for &t in &targ_vals {
                    changed_bits |= b ^ t;
                }
            }
            byte_deltas.push(ByteDelta {
                offset,
                baseline_values: base_vals.into_iter().collect(),
                target_values: targ_vals.into_iter().collect(),
                changed_bit_mask: changed_bits,
            });
        }
    }

    let summary = if byte_deltas.is_empty()
        && only_in_baseline_headers.is_empty()
        && only_in_target_headers.is_empty()
    {
        "No observable payload byte or header differences between baseline and target sessions."
            .to_string()
    } else {
        format!(
            "Found {} differing byte offset(s), {} baseline-only header(s), {} target-only header(s).",
            byte_deltas.len(),
            only_in_baseline_headers.len(),
            only_in_target_headers.len()
        )
    };

    CaptureDiffReport {
        baseline_session_id: baseline.session_id.clone(),
        target_session_id: target.session_id.clone(),
        baseline_packet_count: baseline.packets.len(),
        target_packet_count: target.packets.len(),
        only_in_baseline_headers,
        only_in_target_headers,
        byte_deltas,
        summary,
    }
}

/// Parses a hex byte string (`"BC 01 02"` or `"bc0102"`) into raw bytes.
pub fn parse_hex_bytes(input: &str) -> Result<Vec<u8>> {
    let cleaned: String = input
        .chars()
        .filter(|c| !c.is_whitespace() && *c != ':' && *c != '-')
        .collect();
    if cleaned.is_empty() || !cleaned.is_ascii() || !cleaned.len().is_multiple_of(2) {
        return Err(SystemCoreError::InvalidArgument(format!(
            "Hex payload must contain an even, non-empty number of ASCII hex digits: '{input}'"
        )));
    }
    let mut out = Vec::with_capacity(cleaned.len() / 2);
    for pair in cleaned.as_bytes().as_chunks::<2>().0 {
        let pair_str = std::str::from_utf8(pair).map_err(|_| {
            SystemCoreError::InvalidArgument(format!("Invalid non-ASCII hex input '{input}'"))
        })?;
        let byte = u8::from_str_radix(pair_str, 16).map_err(|_| {
            SystemCoreError::InvalidArgument(format!("Invalid hex byte '{pair_str}' in '{input}'"))
        })?;
        out.push(byte);
    }
    Ok(out)
}

/// Helper to construct a `ResearchPacket` cleanly with auto-formatted hex and length.
#[allow(clippy::too_many_arguments)]
pub fn make_research_packet(
    seq: u64,
    elapsed_ms: u64,
    direction: TransferDirection,
    bus: impl Into<String>,
    interface_number: Option<i32>,
    endpoint: Option<u8>,
    report_id: Option<u8>,
    bytes: Vec<u8>,
) -> ResearchPacket {
    let hex = format_hex(&bytes);
    let length = bytes.len();
    ResearchPacket {
        seq,
        timestamp_utc: current_utc_rfc3339(),
        elapsed_ms,
        direction,
        bus: bus.into(),
        interface_number,
        endpoint,
        report_id,
        length,
        hex,
        bytes,
        correlation_id: None,
        windows_observation: None,
        note: None,
    }
}

fn correlate_request_responses(
    packets: &[ResearchPacket],
    max_correlation_ms: u64,
) -> Vec<RequestResponsePair> {
    let mut pairs = Vec::new();
    for (i, req) in packets.iter().enumerate() {
        if req.direction != TransferDirection::HostToDevice {
            continue;
        }
        for resp in &packets[i + 1..] {
            if resp.direction != TransferDirection::DeviceToHost {
                continue;
            }
            if req.interface_number.is_some()
                && resp.interface_number.is_some()
                && req.interface_number != resp.interface_number
            {
                continue;
            }
            let delta = resp.elapsed_ms.saturating_sub(req.elapsed_ms);
            if delta <= max_correlation_ms {
                pairs.push(RequestResponsePair {
                    request_seq: req.seq,
                    response_seq: resp.seq,
                    latency_ms: delta,
                    interface_number: req.interface_number.or(resp.interface_number),
                    request_hex: req.hex.clone(),
                    response_hex: resp.hex.clone(),
                });
                break;
            }
        }
    }
    pairs
}

fn evaluate_checksum_candidates(packets: &[ResearchPacket]) -> Vec<ChecksumCandidate> {
    let mut sum8_hits = 0usize;
    let mut twos_hits = 0usize;
    let mut xor8_hits = 0usize;
    let mut crc8_smbus_hits = 0usize;
    let mut crc8_maxim_hits = 0usize;
    let mut eval_1b = 0usize;

    let mut crc16_modbus_le_hits = 0usize;
    let mut crc16_ccitt_be_hits = 0usize;
    let mut eval_2b = 0usize;

    for p in packets {
        // Ignore trailing all-zero padding by testing exact non-empty slices >= 3 bytes
        if p.bytes.len() >= 3 {
            eval_1b += 1;
            let body = &p.bytes[..p.bytes.len() - 1];
            let tail = p.bytes[p.bytes.len() - 1];

            let sum8 = body.iter().fold(0u8, |acc, &b| acc.wrapping_add(b));
            if sum8 == tail {
                sum8_hits += 1;
            }
            if (0u8.wrapping_sub(sum8)) == tail {
                twos_hits += 1;
            }
            let xor8 = body.iter().fold(0u8, |acc, &b| acc ^ b);
            if xor8 == tail {
                xor8_hits += 1;
            }
            if crc8_smbus(body) == tail {
                crc8_smbus_hits += 1;
            }
            if crc8_maxim(body) == tail {
                crc8_maxim_hits += 1;
            }
        }
        if p.bytes.len() >= 4 {
            eval_2b += 1;
            let body = &p.bytes[..p.bytes.len() - 2];
            let tail_le =
                u16::from_le_bytes([p.bytes[p.bytes.len() - 2], p.bytes[p.bytes.len() - 1]]);
            let tail_be =
                u16::from_be_bytes([p.bytes[p.bytes.len() - 2], p.bytes[p.bytes.len() - 1]]);
            if crc16_modbus(body) == tail_le {
                crc16_modbus_le_hits += 1;
            }
            if crc16_ccitt_false(body) == tail_be {
                crc16_ccitt_be_hits += 1;
            }
        }
    }

    let all = vec![
        (
            "sum8_mod256",
            1,
            sum8_hits,
            eval_1b,
            "Last byte == sum(bytes[0..n-1]) mod 256",
        ),
        (
            "twos_complement_sum8",
            1,
            twos_hits,
            eval_1b,
            "Last byte == (-sum(bytes[0..n-1])) mod 256",
        ),
        (
            "xor8",
            1,
            xor8_hits,
            eval_1b,
            "Last byte == XOR(bytes[0..n-1])",
        ),
        (
            "crc8_smbus",
            1,
            crc8_smbus_hits,
            eval_1b,
            "CRC-8/SMBUS (poly 0x07, init 0x00)",
        ),
        (
            "crc8_maxim",
            1,
            crc8_maxim_hits,
            eval_1b,
            "CRC-8/MAXIM (poly 0x31 reflected)",
        ),
        (
            "crc16_modbus_le",
            2,
            crc16_modbus_le_hits,
            eval_2b,
            "CRC-16/MODBUS (poly 0xA001, init 0xFFFF, LE)",
        ),
        (
            "crc16_ccitt_false_be",
            2,
            crc16_ccitt_be_hits,
            eval_2b,
            "CRC-16/CCITT-FALSE (poly 0x1021, init 0xFFFF, BE)",
        ),
    ];

    all.into_iter()
        .filter(|(_, _, hits, _, _)| *hits > 0)
        .map(|(alg, len, hits, eval, note)| ChecksumCandidate {
            algorithm: alg.to_string(),
            checksum_byte_length: len,
            matched_packets: hits,
            evaluated_packets: eval,
            note: note.to_string(),
        })
        .collect()
}

pub fn crc8_smbus(data: &[u8]) -> u8 {
    let mut crc = 0u8;
    for &b in data {
        crc ^= b;
        for _ in 0..8 {
            if (crc & 0x80) != 0 {
                crc = (crc << 1) ^ 0x07;
            } else {
                crc <<= 1;
            }
        }
    }
    crc
}

pub fn crc8_maxim(data: &[u8]) -> u8 {
    let mut crc = 0u8;
    for &b in data {
        crc ^= b;
        for _ in 0..8 {
            if (crc & 0x01) != 0 {
                crc = (crc >> 1) ^ 0x8C;
            } else {
                crc >>= 1;
            }
        }
    }
    crc
}

pub fn crc16_modbus(data: &[u8]) -> u16 {
    let mut crc = 0xFFFFu16;
    for &b in data {
        crc ^= u16::from(b);
        for _ in 0..8 {
            if (crc & 0x0001) != 0 {
                crc = (crc >> 1) ^ 0xA001;
            } else {
                crc >>= 1;
            }
        }
    }
    crc
}

pub fn crc16_ccitt_false(data: &[u8]) -> u16 {
    let mut crc = 0xFFFFu16;
    for &b in data {
        crc ^= u16::from(b) << 8;
        for _ in 0..8 {
            if (crc & 0x8000) != 0 {
                crc = (crc << 1) ^ 0x1021;
            } else {
                crc <<= 1;
            }
        }
    }
    crc
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_constant_variable_bytes_bitmasks_crc_and_correlations() {
        let mut session = ResearchSession::new("test-1", "unit-test", Some(0x0600), Some(0x036C));

        let mut req1 = vec![0xBC, 0x01, 0x10];
        let crc1 = crc16_modbus(&req1);
        req1.extend_from_slice(&crc1.to_le_bytes());

        let mut resp1 = vec![0xBC, 0x01, 0x18];
        let crc2 = crc16_modbus(&resp1);
        resp1.extend_from_slice(&crc2.to_le_bytes());

        session.packets.push(make_research_packet(
            1,
            100,
            TransferDirection::HostToDevice,
            "hid",
            Some(4),
            Some(0x04),
            Some(0xBC),
            req1,
        ));
        session.packets.push(make_research_packet(
            2,
            115,
            TransferDirection::DeviceToHost,
            "hid",
            Some(4),
            Some(0x84),
            Some(0xBC),
            resp1,
        ));

        let report = analyze_session(&session, 500);
        assert_eq!(report.total_packets, 2);
        assert_eq!(report.constant_byte_offsets, vec![0, 1]);
        assert!(report.variable_byte_offsets.contains(&2));
        // Offset 2 changed from 0x10 to 0x18 -> bit mask 0x08
        assert_eq!(report.byte_stats[2].bit_change_mask, 0x08);
        assert_eq!(report.correlated_pairs.len(), 1);
        assert_eq!(report.correlated_pairs[0].latency_ms, 15);
        assert!(
            report
                .checksum_candidates
                .iter()
                .any(|c| c.algorithm == "crc16_modbus_le" && c.matched_packets == 2)
        );

        let bin = session.export_binary();
        assert_eq!(&bin[0..4], b"SYSC");
        assert!(session.export_hex_text().contains("ID=0xBC"));
    }

    #[test]
    fn compares_baseline_and_target_captures_accurately() {
        let mut base = ResearchSession::new("idle", "test", None, None);
        base.packets.push(make_research_packet(
            1,
            0,
            TransferDirection::DeviceToHost,
            "hid",
            Some(4),
            None,
            Some(0xFD),
            vec![0xFD, 0x13, 0x7A, 0x00],
        ));

        let mut targ = ResearchSession::new("charging", "test", None, None);
        targ.packets.push(make_research_packet(
            1,
            0,
            TransferDirection::DeviceToHost,
            "hid",
            Some(4),
            None,
            Some(0xFD),
            vec![0xFD, 0x13, 0x7B, 0x01],
        ));

        let diff = compare_sessions(&base, &targ);
        assert_eq!(diff.byte_deltas.len(), 2);
        assert_eq!(diff.byte_deltas[0].offset, 2);
        assert_eq!(diff.byte_deltas[0].changed_bit_mask, 0x01);
        assert_eq!(diff.byte_deltas[1].offset, 3);
    }

    #[test]
    fn parses_valid_and_rejects_malformed_hex_payloads() {
        assert_eq!(parse_hex_bytes("BC 01 ff").unwrap(), vec![0xBC, 0x01, 0xFF]);
        assert_eq!(parse_hex_bytes("bc:01-ff").unwrap(), vec![0xBC, 0x01, 0xFF]);
        assert!(parse_hex_bytes("").is_err());
        assert!(parse_hex_bytes("ABC").is_err());
        assert!(parse_hex_bytes("ZZ").is_err());
        // Multi-byte UTF-8 with even byte length must error cleanly, never panic on char boundary.
        assert!(parse_hex_bytes("aéa").is_err());
    }
}
