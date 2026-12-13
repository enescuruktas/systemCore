//! Clean-room AULA F87 Pro (`258A:010C`, `MI_01&COL06`, Report ID `0x06`, 520-byte) protocol codec.
//!
//! Cross-verified against two MIT-licensed AULA F87 Pro implementations
//! (`meursault03/aula-f87pro-linux` and `Roserrosie/f87pro-web-driver`) whose 240-byte wire HID
//! descriptor matches the connected `258A:010C` keyboard byte-for-byte.
//!
//! Safety guarantees:
//! - Read-Modify-Write only: callers must read current hardware blocks, verify `5A A5` signatures,
//!   mutate only allowlisted byte offsets/slots, and verify readback after writing.
//! - Factory reset (`0x11`), unknown opcodes, and bootloader/ISP/DFU opcodes (`0xF0..=0xFF`) are
//!   permanently blocked.

use crate::command::AulaCommand;
use crate::error::{AulaError, AulaResult};
use crate::layout::{
    hardware_slot_for_key_id, key_id_for_hardware_slot, tkl_87_ansi_layout, valid_hardware_slots,
};
use crate::model::{
    AccessMode, AulaModelVariant, KeyAction, KeyBinding, KeyLayer, KeymapConfig, LightingConfig,
    LightingEffect, MacroDefinition, MacroRepeatMode, MacroStep, PerKeyColorEntry,
    ReactiveStreamMode, RgbColor, SideLightConfig, SideLightMode,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use system_core::{ProtocolCodec, Result as CoreResult, SystemCoreError};
use system_protocol::format_hex;

/// Windows HID buffer length for `MI_01&COL05` (Report ID `0x05` + 5B payload).
pub const FEATURE_CMD_REPORT_ID: u8 = 0x05;
pub const FEATURE_CMD_REPORT_LEN: usize = 6;

/// Windows HID buffer length for `MI_01&COL06` (Report ID `0x06` + 519B payload).
pub const FEATURE_DATA_REPORT_ID: u8 = 0x06;
pub const FEATURE_DATA_REPORT_LEN: usize = 520;

/// Hardware identity fingerprints returned by `0x82` (`sub = 1`, `len = 6`).
pub const F87_IDENTITY_FINGERPRINT: [u8; 6] = [0x03, 0x00, 0x00, 0x00, 0x00, 0x8F];
pub const F87PRO_IDENTITY_FINGERPRINT: [u8; 6] = [0x03, 0x00, 0x00, 0x00, 0x01, 0x0B];
/// Live-verified AULA F87 Pro fingerprint observed on `258A:010C` (`bcdDevice=0x0100`, `2026-12-13`)
/// with identical `5A A5` `0x84`/`0x8A`/`0x83` block structures.
pub const F87PRO_ALT_IDENTITY_FINGERPRINT: [u8; 6] = [0x03, 0x00, 0x00, 0x00, 0x03, 0x66];

/// Verified AULA F87 Pro payload block sizes.
pub const LED_BLOCK_LEN: usize = 128;
pub const RGB_PALETTE_LEN: usize = 512;
pub const MATRIX_LAYER_LEN: usize = 512;
pub const MACRO_TABLE_LEN: usize = 4096;
pub const MACRO_CHUNK_COUNT: u8 = 8;
pub const PER_KEY_BLOCK_LEN: usize = 384;
pub const PER_KEY_COMPACT_LEN: usize = 378;
pub const PER_KEY_PLANE_LEN: usize = 126;
pub const CUSTOM_PER_KEY_EFFECT_ID: u8 = 21;
/// Hardcoded wired real-time volatile RGB frame header (`0x08`); never vary this header because
/// vendor drivers reuse `0x08` with other headers for memory writes.
pub const WIRED_LIVE_HEADER: [u8; 8] = [0x06, 0x08, 0x00, 0x00, 0x01, 0x00, 0x7A, 0x01];
pub const WIRED_LIVE_MAX_KEYS: usize = 122;

/// Firmware `LedMask=0x22120` hides effects 6, 9, 14, and 18 (switching to them turns LEDs off).
pub const LED_MASK: u32 = 0x22120;
pub const SUPPORTED_LED_EFFECT_IDS: &[u8] = &[0, 1, 2, 3, 4, 5, 7, 8, 10, 11, 12, 13, 15, 16, 17];

/// Standard 7-color AULA side-light hardware palette (`0..=6`; `7` = white/cycle).
const SIDE_PALETTE: [RgbColor; 7] = [
    RgbColor { r: 255, g: 0, b: 0 },
    RgbColor { r: 0, g: 255, b: 0 },
    RgbColor { r: 0, g: 0, b: 255 },
    RgbColor {
        r: 255,
        g: 255,
        b: 0,
    },
    RgbColor {
        r: 255,
        g: 0,
        b: 255,
    },
    RgbColor {
        r: 0,
        g: 255,
        b: 255,
    },
    RgbColor {
        r: 255,
        g: 255,
        b: 255,
    },
];

/// Supported sleep timer presets in minutes (`0` = disabled; hardware encodes `minutes * 2` in 30s units).
pub const SUPPORTED_SLEEP_MINUTES: &[u8] = &[0, 1, 2, 3, 4, 5, 10, 15, 20];
const ALLOWED_RAW_SLEEP_VALUES: &[u8] = &[0, 1, 2, 3, 4, 6, 8, 10, 20, 30, 40];

/// `5A A5` block integrity signature shared by LED, RGB palette, and matrix blocks.
pub const BLOCK_SIGNATURE: [u8; 2] = [0x5A, 0xA5];
pub const LED_SIG_OFFSET: usize = 0x7E;
pub const RGB_SIG_OFFSET: usize = 0x1FA;
pub const MATRIX_SIG_OFFSET: usize = 508;

/// Palette geometry (`cmd 0x0A / 0x8A`): 7 colors x 3 bytes per segment, segments 1..=13.
const RGB_SEG_LEN: usize = 21;
const RGB_COLOR_COUNT: usize = 7;
const RGB_MIN_SEGMENT: usize = 1;
const RGB_MAX_SEGMENT: usize = 13;

/// Matrix key slot reserved for physical `Fn` (permanently protected from overwrite).
const FN_HARDWARE_SLOT: u8 = 59;

/// Factory reset (`0x11`), firmware-code dump opcodes (`0x88, 0x8B, 0x8E, 0x91`), and
/// Bootloader / ISP / DFU / Flash-erase opcodes that are permanently forbidden.
const FORBIDDEN_OPCODES: &[u8] = &[
    0x11, 0x88, 0x8B, 0x8E, 0x91, 0xF0, 0xF1, 0xF2, 0xF5, 0xFA, 0xFC, 0xFD, 0xFE, 0xFF,
];

/// Allowlisted AULA F87 Pro wired Feature Report `0x06` opcodes.
///
/// NOTE: `0x08` (volatile real-time RGB stream) is intentionally excluded from `AllowedOpcode` and
/// may ONLY be constructed via `build_volatile_realtime_frame` with hardcoded `WIRED_LIVE_HEADER`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum AllowedOpcode {
    SetMatrix = 0x03,
    SetLedConfig = 0x04,
    SetMacros = 0x05,
    SetPerKey = 0x06,
    SetRgbPalette = 0x0A,
    GetIdentity = 0x82,
    GetMatrix = 0x83,
    GetLedConfig = 0x84,
    GetMacros = 0x85,
    GetPerKey = 0x86,
    GetRgbPalette = 0x8A,
}

impl AllowedOpcode {
    pub fn from_byte(byte: u8) -> Option<Self> {
        match byte {
            0x03 => Some(Self::SetMatrix),
            0x04 => Some(Self::SetLedConfig),
            0x05 => Some(Self::SetMacros),
            0x06 => Some(Self::SetPerKey),
            0x0A => Some(Self::SetRgbPalette),
            0x82 => Some(Self::GetIdentity),
            0x83 => Some(Self::GetMatrix),
            0x84 => Some(Self::GetLedConfig),
            0x85 => Some(Self::GetMacros),
            0x86 => Some(Self::GetPerKey),
            0x8A => Some(Self::GetRgbPalette),
            _ => None,
        }
    }
}

/// Wire frame variants for SinoWealth `258A:010C` Feature channels (`COL05` & `COL06`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WiredReportFrame {
    /// 6-byte frame (`Report ID 0x05`).
    Command6([u8; FEATURE_CMD_REPORT_LEN]),
    /// 520-byte configuration/lighting/matrix/macro block (`Report ID 0x06`).
    Data520(Vec<u8>),
}

/// Single step in an execution or dry-run plan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TransferStep {
    SetFeature {
        collection_tag: String,
        report_id: u8,
        length: usize,
        classification: AccessMode,
        preview_hex: String,
        #[serde(skip)]
        bytes: Vec<u8>,
    },
    GetFeature {
        collection_tag: String,
        report_id: u8,
        length: usize,
    },
}

/// Pure `ProtocolCodec` implementation for AULA F87 Pro `258A:010C` 520B Feature Reports.
#[derive(Debug, Default, Clone, Copy)]
pub struct Wired520Codec;

impl ProtocolCodec for Wired520Codec {
    type Frame = WiredReportFrame;

    fn decode(&self, raw: &[u8]) -> CoreResult<Self::Frame> {
        decode_wired_frame(raw).map_err(|e| SystemCoreError::ProtocolError(e.to_string()))
    }

    fn encode(&self, frame: &Self::Frame) -> CoreResult<Vec<u8>> {
        encode_wired_frame(frame).map_err(|e| SystemCoreError::ProtocolError(e.to_string()))
    }
}

/// Computes an additive 8-bit checksum modulo 256 over a byte slice.
pub fn sum_checksum_u8(bytes: &[u8]) -> u8 {
    bytes.iter().fold(0u8, |acc, &b| acc.wrapping_add(b))
}

/// Decodes and validates a raw 6B (`0x05`) or 520B (`0x06`) feature report buffer.
pub fn decode_wired_frame(raw: &[u8]) -> AulaResult<WiredReportFrame> {
    let Some(&report_id) = raw.first() else {
        return Err(AulaError::ProtocolError(
            "Empty wired feature report buffer".to_string(),
        ));
    };

    match report_id {
        FEATURE_CMD_REPORT_ID => {
            if raw.len() != FEATURE_CMD_REPORT_LEN {
                return Err(AulaError::ProtocolError(format!(
                    "Report ID 0x05 requires exactly {FEATURE_CMD_REPORT_LEN} bytes, got {}",
                    raw.len()
                )));
            }
            if FORBIDDEN_OPCODES.contains(&raw[1]) {
                return Err(AulaError::ForbiddenCommand(format!(
                    "Forbidden command opcode 0x{:02X} in 6-byte frame",
                    raw[1]
                )));
            }
            let mut arr = [0u8; FEATURE_CMD_REPORT_LEN];
            arr.copy_from_slice(raw);
            Ok(WiredReportFrame::Command6(arr))
        }
        FEATURE_DATA_REPORT_ID => {
            if raw.len() != FEATURE_DATA_REPORT_LEN {
                return Err(AulaError::ProtocolError(format!(
                    "Report ID 0x06 requires exactly {FEATURE_DATA_REPORT_LEN} bytes, got {}",
                    raw.len()
                )));
            }
            let opcode = raw[1];
            if FORBIDDEN_OPCODES.contains(&opcode) {
                return Err(AulaError::ForbiddenCommand(format!(
                    "Forbidden opcode 0x{opcode:02X} in 520-byte frame"
                )));
            }
            if AllowedOpcode::from_byte(opcode).is_none() {
                return Err(AulaError::ForbiddenCommand(format!(
                    "Opcode 0x{opcode:02X} is not on the validated F87 Pro protocol allowlist"
                )));
            }
            let payload_len = usize::from(u16::from_le_bytes([raw[6], raw[7]]));
            if payload_len > 512 {
                return Err(AulaError::ProtocolError(format!(
                    "520-byte frame payload length {payload_len} exceeds 512-byte ceiling"
                )));
            }
            Ok(WiredReportFrame::Data520(raw.to_vec()))
        }
        other => Err(AulaError::ProtocolError(format!(
            "Unsupported wired HID Report ID 0x{other:02X} (expected 0x05 or 0x06)"
        ))),
    }
}

/// Validates and serializes a `WiredReportFrame`, enforcing length and opcode allowlists.
pub fn encode_wired_frame(frame: &WiredReportFrame) -> AulaResult<Vec<u8>> {
    match frame {
        WiredReportFrame::Command6(arr) => {
            if arr[0] != FEATURE_CMD_REPORT_ID {
                return Err(AulaError::ProtocolError(format!(
                    "Command6 frame must start with Report ID 0x05, got 0x{:02X}",
                    arr[0]
                )));
            }
            if FORBIDDEN_OPCODES.contains(&arr[1]) {
                return Err(AulaError::ForbiddenCommand(format!(
                    "Blocked forbidden opcode 0x{:02X} in Command6 frame",
                    arr[1]
                )));
            }
            Ok(arr.to_vec())
        }
        WiredReportFrame::Data520(buf) => {
            if buf.len() != FEATURE_DATA_REPORT_LEN {
                return Err(AulaError::ProtocolError(format!(
                    "Data520 frame must be exactly {FEATURE_DATA_REPORT_LEN} bytes, got {}",
                    buf.len()
                )));
            }
            if buf[0] != FEATURE_DATA_REPORT_ID {
                return Err(AulaError::ProtocolError(format!(
                    "Data520 frame must start with Report ID 0x06, got 0x{:02X}",
                    buf[0]
                )));
            }
            let opcode = buf[1];
            if FORBIDDEN_OPCODES.contains(&opcode) {
                return Err(AulaError::ForbiddenCommand(format!(
                    "Blocked forbidden opcode 0x{opcode:02X}"
                )));
            }
            if AllowedOpcode::from_byte(opcode).is_none() {
                return Err(AulaError::ForbiddenCommand(format!(
                    "Opcode 0x{opcode:02X} is not on the validated F87 Pro protocol allowlist"
                )));
            }
            let payload_len = usize::from(u16::from_le_bytes([buf[6], buf[7]]));
            if payload_len > 512 {
                return Err(AulaError::ProtocolError(format!(
                    "520-byte frame payload length {payload_len} exceeds 512-byte ceiling"
                )));
            }
            Ok(buf.clone())
        }
    }
}

/// Builds a 520-byte Report ID `0x06` Feature frame:
/// `[0x06, cmd, sub, 0x00, total_packets, packet_index, len_lo, len_hi, payload...]`
pub fn build_feature_frame(
    op: AllowedOpcode,
    sub: u8,
    total_packets: u8,
    packet_index: u8,
    payload: &[u8],
) -> AulaResult<Vec<u8>> {
    if FORBIDDEN_OPCODES.contains(&(op as u8)) {
        return Err(AulaError::ForbiddenCommand(format!(
            "Opcode 0x{:02X} is forbidden",
            op as u8
        )));
    }
    if payload.len() > 512 {
        return Err(AulaError::ProtocolError(format!(
            "520-byte frame payload overflow: {} bytes exceeds 512-byte ceiling",
            payload.len()
        )));
    }
    let len_u16 = payload.len() as u16;
    let len_le = len_u16.to_le_bytes();
    let mut buf = vec![0u8; FEATURE_DATA_REPORT_LEN];
    buf[0] = FEATURE_DATA_REPORT_ID;
    buf[1] = op as u8;
    buf[2] = sub;
    buf[3] = 0x00;
    buf[4] = total_packets;
    buf[5] = packet_index;
    buf[6] = len_le[0];
    buf[7] = len_le[1];
    buf[8..8 + payload.len()].copy_from_slice(payload);
    encode_wired_frame(&WiredReportFrame::Data520(buf))
}

/// Builds a single-packet read request frame (`0x82`, `0x83`, `0x84`, `0x86`, `0x8A`).
pub fn build_read_request(op: AllowedOpcode, sub: u8, length: u16) -> AulaResult<Vec<u8>> {
    let valid = matches!(
        (op, sub, length),
        (AllowedOpcode::GetIdentity, 1, 6)
            | (AllowedOpcode::GetLedConfig, 0, 128)
            | (AllowedOpcode::GetRgbPalette, 0, 512)
            | (AllowedOpcode::GetPerKey, 0, 384)
            | (AllowedOpcode::GetPerKey, 0, 378)
            | (AllowedOpcode::GetMatrix, 0..=3, 512)
    );
    if !valid {
        return Err(AulaError::ProtocolError(format!(
            "Invalid F87 Pro read request: op=0x{:02X}, sub={sub}, len={length}",
            op as u8
        )));
    }
    let len_le = length.to_le_bytes();
    let mut buf = vec![0u8; FEATURE_DATA_REPORT_LEN];
    buf[0] = FEATURE_DATA_REPORT_ID;
    buf[1] = op as u8;
    buf[2] = sub;
    buf[3] = 0x00;
    buf[4] = 1;
    buf[5] = 0;
    buf[6] = len_le[0];
    buf[7] = len_le[1];
    encode_wired_frame(&WiredReportFrame::Data520(buf))
}

/// Builds a 512-byte macro chunk frame (`0x85` read or `0x05` write, `chunk` in `0..8`).
pub fn build_macro_chunk_request(
    op: AllowedOpcode,
    chunk: u8,
    data: Option<&[u8]>,
) -> AulaResult<Vec<u8>> {
    if !matches!(op, AllowedOpcode::GetMacros | AllowedOpcode::SetMacros)
        || chunk >= MACRO_CHUNK_COUNT
    {
        return Err(AulaError::ProtocolError(format!(
            "Invalid macro chunk request: op=0x{:02X}, chunk={chunk}",
            op as u8
        )));
    }
    let mut buf = vec![0u8; FEATURE_DATA_REPORT_LEN];
    buf[0] = FEATURE_DATA_REPORT_ID;
    buf[1] = op as u8;
    buf[2] = 0x00;
    buf[3] = 0x00;
    buf[4] = MACRO_CHUNK_COUNT;
    buf[5] = chunk;
    buf[6] = 0x00;
    buf[7] = 0x02; // 512 bytes LE
    if let Some(chunk_data) = data {
        if chunk_data.len() != 512 {
            return Err(AulaError::ProtocolError(format!(
                "Macro chunk write requires 512 bytes, got {}",
                chunk_data.len()
            )));
        }
        buf[8..520].copy_from_slice(chunk_data);
    }
    encode_wired_frame(&WiredReportFrame::Data520(buf))
}

/// Parses a `GetFeature(0x06)` response buffer, echoing `expected_cmd` and slicing `expected_len` bytes.
pub fn parse_feature_response(
    raw: &[u8],
    expected_cmd: u8,
    expected_len: usize,
) -> AulaResult<Vec<u8>> {
    if expected_len == 0 || expected_len > 512 {
        return Err(AulaError::ProtocolError(format!(
            "Invalid expected feature response length {expected_len}"
        )));
    }
    let payload_offset = if raw.len() >= 2
        && raw[0] == FEATURE_DATA_REPORT_ID
        && raw[1] == expected_cmd
    {
        8usize
    } else if !raw.is_empty() && raw[0] == expected_cmd {
        7usize
    } else {
        let head = format_hex(&raw[..raw.len().min(8)]);
        return Err(AulaError::ProtocolError(format!(
            "Unexpected Feature 0x06 response header (expected cmd 0x{expected_cmd:02X}, got [{head}])"
        )));
    };

    raw.get(payload_offset..payload_offset + expected_len)
        .map(|s| s.to_vec())
        .ok_or_else(|| {
            AulaError::ProtocolError(format!(
                "Feature response too short: got {} bytes, need at least {}",
                raw.len(),
                payload_offset + expected_len
            ))
        })
}

/// Identifies the physical keyboard variant from the 6-byte `0x82` hardware fingerprint.
pub fn identify_model(fingerprint: &[u8]) -> Option<AulaModelVariant> {
    if fingerprint == F87PRO_IDENTITY_FINGERPRINT || fingerprint == F87PRO_ALT_IDENTITY_FINGERPRINT
    {
        Some(AulaModelVariant::F87Pro)
    } else if fingerprint == F87_IDENTITY_FINGERPRINT {
        Some(AulaModelVariant::F87)
    } else {
        None
    }
}

pub fn led_signature_ok(block: &[u8]) -> bool {
    block.len() == LED_BLOCK_LEN
        && block[LED_SIG_OFFSET] == BLOCK_SIGNATURE[0]
        && block[LED_SIG_OFFSET + 1] == BLOCK_SIGNATURE[1]
}

pub fn rgb_signature_ok(block: &[u8]) -> bool {
    block.len() == RGB_PALETTE_LEN
        && block[RGB_SIG_OFFSET] == BLOCK_SIGNATURE[0]
        && block[RGB_SIG_OFFSET + 1] == BLOCK_SIGNATURE[1]
}

pub fn matrix_signature_ok(block: &[u8]) -> bool {
    block.len() == MATRIX_LAYER_LEN
        && block[MATRIX_SIG_OFFSET..MATRIX_SIG_OFFSET + 4]
            == [0x00, 0x00, BLOCK_SIGNATURE[0], BLOCK_SIGNATURE[1]]
}

/// Maps `LightingEffect` to verified F87 Pro hardware effect ID (`0..=17`, excluding masked `6, 9, 14, 18`).
pub fn effect_to_hw_id(effect: LightingEffect) -> AulaResult<u8> {
    let hw_id = match effect {
        LightingEffect::Off => 0,
        LightingEffect::Static => 1,
        LightingEffect::Breathing => 2,
        LightingEffect::RainbowWave => 3,
        LightingEffect::ReactiveSingle => 4,
        LightingEffect::Raindrop => 5,
        LightingEffect::ReactiveRipple => 7,
        LightingEffect::Starlight => 8,
        LightingEffect::Snake => 10,
        LightingEffect::NeonStream => 11,
        LightingEffect::Aurora => 12,
        LightingEffect::SineWave => 13,
        LightingEffect::Vortex => 15,
        LightingEffect::SpectrumCycle => 16,
        LightingEffect::Fireworks => 17,
        LightingEffect::Tornado | LightingEffect::MusicReactive | LightingEffect::CustomPerKey => {
            return Err(AulaError::ValidationError(format!(
                "Lighting effect '{effect:?}' is not supported by verified AULA F87 Pro wired 0x04 firmware"
            )));
        }
    };
    if hw_id > 0 && ((LED_MASK >> (hw_id - 1)) & 1 != 0) {
        return Err(AulaError::ValidationError(format!(
            "Hardware effect ID {hw_id} is masked by F87 Pro LedMask=0x{LED_MASK:X}"
        )));
    }
    Ok(hw_id)
}

/// Maps a verified F87 Pro hardware effect ID back to `LightingEffect`.
pub fn hw_id_to_effect(id: u8) -> LightingEffect {
    match id {
        0 => LightingEffect::Off,
        1 => LightingEffect::Static,
        2 => LightingEffect::Breathing,
        3 => LightingEffect::RainbowWave,
        4 => LightingEffect::ReactiveSingle,
        5 => LightingEffect::Raindrop,
        7 => LightingEffect::ReactiveRipple,
        8 => LightingEffect::Starlight,
        10 => LightingEffect::Snake,
        11 => LightingEffect::NeonStream,
        12 => LightingEffect::Aurora,
        13 => LightingEffect::SineWave,
        15 => LightingEffect::Vortex,
        16 => LightingEffect::SpectrumCycle,
        17 => LightingEffect::Fireworks,
        CUSTOM_PER_KEY_EFFECT_ID => LightingEffect::CustomPerKey,
        _ => LightingEffect::Off,
    }
}

pub fn side_mode_to_hw_byte(mode: SideLightMode) -> u8 {
    match mode {
        SideLightMode::Off => 0,
        SideLightMode::Flow => 1,
        SideLightMode::Breathing => 2,
        SideLightMode::Static => 3,
        SideLightMode::Neon => 4,
    }
}

pub fn hw_byte_to_side_mode(raw: u8) -> SideLightMode {
    match raw {
        0 => SideLightMode::Off,
        1 => SideLightMode::Flow,
        2 => SideLightMode::Breathing,
        3 => SideLightMode::Static,
        4 => SideLightMode::Neon,
        _ => SideLightMode::Off,
    }
}

pub fn side_color_index_to_rgb(idx: u8) -> RgbColor {
    SIDE_PALETTE
        .get(usize::from(idx))
        .copied()
        .unwrap_or(SIDE_PALETTE[6])
}

pub fn rgb_to_side_color_index(color: RgbColor) -> u8 {
    SIDE_PALETTE
        .iter()
        .enumerate()
        .min_by_key(|(_, p)| {
            let dr = i32::from(color.r) - i32::from(p.r);
            let dg = i32::from(color.g) - i32::from(p.g);
            let db = i32::from(color.b) - i32::from(p.b);
            dr * dr + dg * dg + db * db
        })
        .map_or(6, |(idx, _)| idx as u8)
}

/// Parsed fields from the 128-byte AULA F87 Pro LED / global settings block (`0x84`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedLedBlock {
    pub effect: LightingEffect,
    pub effect_hw_id: u8,
    pub brightness: u8,
    pub speed: u8,
    pub color_index: u8,
    pub side_mode: SideLightMode,
    pub side_color_index: u8,
    pub side_brightness: u8,
    pub side_speed: u8,
    pub debounce_stage: u8,
    pub sleep_minutes: u8,
}

/// Parses a verified 128-byte LED/global configuration block (`0x84`).
pub fn parse_led_block(block: &[u8; LED_BLOCK_LEN]) -> AulaResult<ParsedLedBlock> {
    if !led_signature_ok(block) {
        return Err(AulaError::ProtocolError(
            "Invalid 128-byte LED configuration signature (expected 5A A5 at 0x7E)".to_string(),
        ));
    }
    let raw_debounce = block[0x03];
    if raw_debounce > 4 {
        return Err(AulaError::ProtocolError(format!(
            "Unexpected hardware debounce value {raw_debounce} (expected 0..=4)"
        )));
    }
    let effect_hw_id = block[0x0A];
    let effect = hw_id_to_effect(effect_hw_id);
    let (brightness, speed, color_index) = if (1..=18).contains(&effect_hw_id) {
        let slot = 0x3A + 2 * usize::from(effect_hw_id - 1);
        (
            block[slot].min(4),
            (block[slot + 1] >> 4).min(4),
            block[slot + 1] & 0x0F,
        )
    } else {
        (0, 2, 7)
    };
    let raw_sleep = block[0x18];
    let sleep_minutes = match raw_sleep {
        0 => 0,
        1 | 2 => 1,
        3 => 2,
        other => other / 2,
    };
    Ok(ParsedLedBlock {
        effect,
        effect_hw_id,
        brightness,
        speed,
        color_index,
        side_mode: hw_byte_to_side_mode(block[0x12]),
        side_color_index: block[0x13].min(7),
        side_brightness: block[0x14].min(4),
        side_speed: block[0x15].min(4),
        debounce_stage: raw_debounce + 1,
        sleep_minutes,
    })
}

/// Applies `LightingConfig` onto an existing 128-byte LED block, preserving all unrelated bytes.
pub fn apply_lighting_to_led_block(
    current: &[u8; LED_BLOCK_LEN],
    cfg: &LightingConfig,
) -> AulaResult<[u8; LED_BLOCK_LEN]> {
    if cfg.brightness > 4 || cfg.speed > 4 {
        return Err(AulaError::ValidationError(format!(
            "Brightness ({}) and speed ({}) must be in 0..=4",
            cfg.brightness, cfg.speed
        )));
    }
    let hw_id = effect_to_hw_id(cfg.effect)?;
    let mut next = *current;
    next[0x09] = 0x00;
    next[0x0A] = hw_id;
    if (1..=18).contains(&hw_id) {
        let slot = 0x3A + 2 * usize::from(hw_id - 1);
        let color_idx = if cfg.rainbow_mode { 7 } else { 0 };
        next[slot] = cfg.brightness;
        next[slot + 1] = (cfg.speed << 4) | color_idx;
    }
    check_led_write(current, &next)?;
    Ok(next)
}

/// Applies `SideLightConfig` onto offsets `0x12..=0x15` of an existing 128-byte LED block.
pub fn apply_side_light_to_led_block(
    current: &[u8; LED_BLOCK_LEN],
    cfg: &SideLightConfig,
) -> AulaResult<[u8; LED_BLOCK_LEN]> {
    if cfg.brightness > 4 || cfg.speed > 4 {
        return Err(AulaError::ValidationError(format!(
            "Side lighting brightness ({}) and speed ({}) must be in 0..=4",
            cfg.brightness, cfg.speed
        )));
    }
    let mut next = *current;
    next[0x12] = side_mode_to_hw_byte(cfg.mode);
    next[0x13] = rgb_to_side_color_index(cfg.color);
    next[0x14] = cfg.brightness;
    next[0x15] = cfg.speed;
    check_led_write(current, &next)?;
    Ok(next)
}

/// Activates custom per-key RGB mode (`flag=1` at `0x09`, `effect=21` at `0x0A`) on a 128B LED block.
pub fn apply_custom_per_key_mode_to_led_block(
    current: &[u8; LED_BLOCK_LEN],
) -> AulaResult<[u8; LED_BLOCK_LEN]> {
    let mut next = *current;
    next[0x09] = 1;
    next[0x0A] = CUSTOM_PER_KEY_EFFECT_ID;
    check_led_write(current, &next)?;
    Ok(next)
}

/// Applies debounce stage (`1..=5`, stored as `0..=4` at `0x03`) onto an existing 128-byte LED block.
pub fn apply_debounce_to_led_block(
    current: &[u8; LED_BLOCK_LEN],
    stage: u8,
) -> AulaResult<[u8; LED_BLOCK_LEN]> {
    if !(1..=5).contains(&stage) {
        return Err(AulaError::ValidationError(format!(
            "Debounce stage {stage} out of range 1..=5"
        )));
    }
    let mut next = *current;
    next[0x03] = stage - 1;
    check_led_write(current, &next)?;
    Ok(next)
}

/// Applies a verified F87 Pro sleep timeout in minutes (`0, 1, 2, 3, 4, 5, 10, 15, 20`) at `0x18`.
pub fn apply_sleep_minutes_to_led_block(
    current: &[u8; LED_BLOCK_LEN],
    minutes: u8,
) -> AulaResult<[u8; LED_BLOCK_LEN]> {
    if !SUPPORTED_SLEEP_MINUTES.contains(&minutes) {
        return Err(AulaError::ValidationError(format!(
            "Sleep timer {minutes} min unsupported on F87 Pro (supported: {SUPPORTED_SLEEP_MINUTES:?})"
        )));
    }
    let mut next = *current;
    next[0x18] = minutes.saturating_mul(2);
    check_led_write(current, &next)?;
    Ok(next)
}

/// Final pre-write guard for the 128-byte LED block: checks signatures, allowlisted offsets, and bounds.
pub fn check_led_write(
    current: &[u8; LED_BLOCK_LEN],
    next: &[u8; LED_BLOCK_LEN],
) -> AulaResult<()> {
    if !led_signature_ok(current) {
        return Err(AulaError::ProtocolError(
            "Current device 128-byte LED block lacks valid 5A A5 signature".to_string(),
        ));
    }
    if !led_signature_ok(next) {
        return Err(AulaError::ProtocolError(
            "Proposed 128-byte LED block lacks valid 5A A5 signature".to_string(),
        ));
    }
    for idx in 0..LED_BLOCK_LEN {
        if current[idx] != next[idx] {
            let allowed = matches!(idx, 0x03 | 0x09 | 0x0A | 0x12..=0x15 | 0x18 | 0x3A..=0x5D);
            if !allowed {
                return Err(AulaError::ForbiddenCommand(format!(
                    "Refusing to modify unverified LED block offset 0x{idx:02X}"
                )));
            }
        }
    }
    if current[0x03] != next[0x03] && next[0x03] > 4 {
        return Err(AulaError::ValidationError(format!(
            "Invalid raw debounce byte {} (expected 0..=4)",
            next[0x03]
        )));
    }
    if current[0x12] != next[0x12] && next[0x12] > 4 {
        return Err(AulaError::ValidationError(format!(
            "Invalid side light mode byte {} (expected 0..=4)",
            next[0x12]
        )));
    }
    if current[0x13] != next[0x13] && next[0x13] > 7 {
        return Err(AulaError::ValidationError(format!(
            "Invalid side light color byte {} (expected 0..=7)",
            next[0x13]
        )));
    }
    if current[0x14] != next[0x14] && next[0x14] > 4 {
        return Err(AulaError::ValidationError(format!(
            "Invalid side light brightness byte {} (expected 0..=4)",
            next[0x14]
        )));
    }
    if current[0x15] != next[0x15] && next[0x15] > 4 {
        return Err(AulaError::ValidationError(format!(
            "Invalid side light speed byte {} (expected 0..=4)",
            next[0x15]
        )));
    }
    if current[0x18] != next[0x18] && !ALLOWED_RAW_SLEEP_VALUES.contains(&next[0x18]) {
        return Err(AulaError::ValidationError(format!(
            "Invalid raw sleep byte {} (expected {ALLOWED_RAW_SLEEP_VALUES:?})",
            next[0x18]
        )));
    }
    if current[0x09] != next[0x09]
        && !(next[0x09] == 0 || (next[0x09] == 1 && next[0x0A] == CUSTOM_PER_KEY_EFFECT_ID))
    {
        return Err(AulaError::ValidationError(format!(
            "Invalid custom mode flag {} for effect {}",
            next[0x09], next[0x0A]
        )));
    }
    if current[0x0A] != next[0x0A]
        && !(SUPPORTED_LED_EFFECT_IDS.contains(&next[0x0A])
            || (next[0x0A] == CUSTOM_PER_KEY_EFFECT_ID && next[0x09] == 1))
    {
        return Err(AulaError::ValidationError(format!(
            "Unsupported hardware LED effect ID {}",
            next[0x0A]
        )));
    }
    Ok(())
}

/// Reads an RGB triplet from the 512-byte palette block (`0x8A`) for effect segment `1..=13` and color `0..=6`.
pub fn read_palette_color(
    palette: &[u8; RGB_PALETTE_LEN],
    effect_hw_id: u8,
    color_idx: u8,
) -> Option<RgbColor> {
    if !rgb_signature_ok(palette) {
        return None;
    }
    let seg = usize::from(effect_hw_id).clamp(RGB_MIN_SEGMENT, RGB_MAX_SEGMENT);
    let color_slot = usize::from(color_idx);
    if color_slot >= RGB_COLOR_COUNT {
        return None;
    }
    let off = seg * RGB_SEG_LEN + color_slot * 3;
    Some(RgbColor {
        r: palette[off],
        g: palette[off + 1],
        b: palette[off + 2],
    })
}

/// Writes `color` into slot `0` of palette segments `1..=13` (`0x0A`), preserving all other slots and `5A A5`.
pub fn apply_primary_color_to_palette(
    current: &[u8; RGB_PALETTE_LEN],
    color: RgbColor,
) -> AulaResult<[u8; RGB_PALETTE_LEN]> {
    if !rgb_signature_ok(current) {
        return Err(AulaError::ProtocolError(
            "Current device 512-byte RGB palette lacks valid 5A A5 signature at 0x1FA".to_string(),
        ));
    }
    let mut next = *current;
    for seg in RGB_MIN_SEGMENT..=RGB_MAX_SEGMENT {
        let off = seg * RGB_SEG_LEN;
        next[off] = color.r;
        next[off + 1] = color.g;
        next[off + 2] = color.b;
    }
    check_rgb_write(current, &next)?;
    Ok(next)
}

/// Final pre-write guard for the 512-byte RGB palette block: checks `5A A5` and segment bounds (`1..=13`).
pub fn check_rgb_write(
    current: &[u8; RGB_PALETTE_LEN],
    next: &[u8; RGB_PALETTE_LEN],
) -> AulaResult<()> {
    if !rgb_signature_ok(current) || !rgb_signature_ok(next) {
        return Err(AulaError::ProtocolError(
            "RGB palette block signature 5A A5 missing at 0x1FA".to_string(),
        ));
    }
    let lo = RGB_MIN_SEGMENT * RGB_SEG_LEN; // 21
    let hi = (RGB_MAX_SEGMENT + 1) * RGB_SEG_LEN; // 294
    for idx in 0..RGB_PALETTE_LEN {
        if current[idx] != next[idx] && (idx < lo || idx >= hi) {
            return Err(AulaError::ForbiddenCommand(format!(
                "Refusing to modify RGB palette byte 0x{idx:03X} outside segments 1..=13"
            )));
        }
    }
    Ok(())
}

/// Final pre-write guard for planar per-key RGB data (`0x86`/`0x06`, `384B` or `378B`):
/// preserves non-key matrix slots and any 6-byte F87 tail (`378..384`).
pub fn check_per_key_write(current: &[u8], next: &[u8]) -> AulaResult<()> {
    if !(current.len() == PER_KEY_BLOCK_LEN || current.len() == PER_KEY_COMPACT_LEN)
        || current.len() != next.len()
    {
        return Err(AulaError::ProtocolError(format!(
            "Per-key block requires matching 384B or 378B buffers (got {} vs {})",
            current.len(),
            next.len()
        )));
    }
    for idx in PER_KEY_COMPACT_LEN..current.len() {
        if current[idx] != next[idx] {
            return Err(AulaError::ForbiddenCommand(format!(
                "Refusing to modify preserved per-key tail byte 0x{idx:03X}"
            )));
        }
    }
    let valid_slots = valid_hardware_slots();
    for idx in 0..PER_KEY_COMPACT_LEN {
        if current[idx] != next[idx] {
            let slot = (idx % PER_KEY_PLANE_LEN) as u8;
            if !valid_slots.contains(&slot) {
                return Err(AulaError::ForbiddenCommand(format!(
                    "Refusing to modify non-key per-key slot {slot} (byte 0x{idx:03X})"
                )));
            }
        }
    }
    Ok(())
}

/// Writes requested per-key colors onto planar R/G/B offsets (`0`, `126`, `252`), preserving untouched keys and 6B tail.
pub fn apply_per_key_colors(current: &[u8], entries: &[PerKeyColorEntry]) -> AulaResult<Vec<u8>> {
    if !(current.len() == PER_KEY_BLOCK_LEN || current.len() == PER_KEY_COMPACT_LEN) {
        return Err(AulaError::ProtocolError(format!(
            "Per-key block requires 384B or 378B buffer, got {}B",
            current.len()
        )));
    }
    let mut next = current.to_vec();
    for entry in entries {
        let slot = usize::from(hardware_slot_for_key_id(&entry.key_id).ok_or_else(|| {
            AulaError::ValidationError(format!("Unknown physical key ID '{}'", entry.key_id))
        })?);
        if slot >= PER_KEY_PLANE_LEN {
            return Err(AulaError::ValidationError(format!(
                "Matrix slot {slot} for key '{}' exceeds 126-byte RGB plane",
                entry.key_id
            )));
        }
        next[slot] = entry.color.r;
        next[PER_KEY_PLANE_LEN + slot] = entry.color.g;
        next[2 * PER_KEY_PLANE_LEN + slot] = entry.color.b;
    }
    check_per_key_write(current, &next)?;
    Ok(next)
}

/// Extracts per-key RGB entries for all 87 TKL keys from a `384B` or `378B` planar per-key buffer.
pub fn extract_per_key_colors(raw: &[u8]) -> AulaResult<Vec<PerKeyColorEntry>> {
    if !(raw.len() == PER_KEY_BLOCK_LEN || raw.len() == PER_KEY_COMPACT_LEN) {
        return Err(AulaError::ProtocolError(format!(
            "Per-key block requires 384B or 378B buffer, got {}B",
            raw.len()
        )));
    }
    let mut out = Vec::with_capacity(87);
    for key in tkl_87_ansi_layout() {
        let slot = usize::from(key.matrix_index);
        if slot < PER_KEY_PLANE_LEN {
            out.push(PerKeyColorEntry {
                key_id: key.id,
                color: RgbColor {
                    r: raw[slot],
                    g: raw[PER_KEY_PLANE_LEN + slot],
                    b: raw[2 * PER_KEY_PLANE_LEN + slot],
                },
            });
        }
    }
    Ok(out)
}

/// Builds one volatile 520B real-time RGB frame with the fixed `WIRED_LIVE_HEADER` (`0x08`).
///
/// Never alters the 8-byte header because firmware reuses `0x08` with other headers for memory writes.
pub fn build_volatile_realtime_frame(
    entries: &[PerKeyColorEntry],
) -> AulaResult<[u8; FEATURE_DATA_REPORT_LEN]> {
    let mut buf = [0u8; FEATURE_DATA_REPORT_LEN];
    buf[..8].copy_from_slice(&WIRED_LIVE_HEADER);
    for entry in entries {
        let slot = usize::from(hardware_slot_for_key_id(&entry.key_id).ok_or_else(|| {
            AulaError::ValidationError(format!("Unknown physical key ID '{}'", entry.key_id))
        })?);
        if slot >= WIRED_LIVE_MAX_KEYS {
            return Err(AulaError::ValidationError(format!(
                "Matrix slot {slot} exceeds live RGB frame key ceiling ({WIRED_LIVE_MAX_KEYS})"
            )));
        }
        let off = 8 + 3 * slot;
        buf[off] = entry.color.r;
        buf[off + 1] = entry.color.g;
        buf[off + 2] = entry.color.b;
    }
    if buf[..8] != WIRED_LIVE_HEADER {
        return Err(AulaError::ForbiddenCommand(
            "Refused volatile real-time frame with modified 0x08 header".to_string(),
        ));
    }
    Ok(buf)
}

/// Encodes a `KeyAction` into the 4-byte AULA F87 Pro key matrix representation `[b0, b1, b2, b3]`.
pub fn encode_key_action(
    action: &KeyAction,
    macro_slots: &BTreeMap<String, u8>,
) -> AulaResult<[u8; 4]> {
    match action {
        KeyAction::Disabled => Ok([0x00, 0x00, 0x00, 0x00]),
        KeyAction::Standard { hid_usage } => {
            if (0xE0..=0xE7).contains(hid_usage) {
                let bit = 1u8 << (hid_usage - 0xE0);
                Ok([0x00, bit, 0x00, 0x00])
            } else {
                Ok([0x00, 0x00, 0x00, *hid_usage])
            }
        }
        KeyAction::ModifierCombo {
            modifiers,
            hid_usage,
        } => Ok([0x00, *modifiers, 0x00, *hid_usage]),
        KeyAction::Consumer { usage_id } => {
            let be = usage_id.to_be_bytes();
            Ok([0x02, 0x00, be[0], be[1]])
        }
        KeyAction::MouseButton { button } => {
            if !matches!(button, 1..=5 | 8 | 9) {
                return Err(AulaError::ValidationError(format!(
                    "Unsupported mouse button code {button} (allowed: 1..=5, 8, 9)"
                )));
            }
            Ok([0x01, *button, 0x01, 0x00])
        }
        KeyAction::MacroRef { macro_id } => {
            let Some(&slot) = macro_slots.get(macro_id) else {
                return Err(AulaError::ValidationError(format!(
                    "Macro '{macro_id}' has not been assigned an onboard macro slot yet"
                )));
            };
            if slot >= 200 {
                return Err(AulaError::ValidationError(format!(
                    "Macro slot {slot} exceeds onboard limit (0..199)"
                )));
            }
            Ok([0x03, 0x01, 0x01, slot])
        }
    }
}

/// Decodes a 4-byte key matrix entry when it represents a standard/combo/mouse/consumer/macro/disabled action.
/// Returns `None` for built-in firmware functions (`0x07`), lighting keys (`0x08`), and Fn keys (`0x0D`).
pub fn decode_key_action(bytes: [u8; 4]) -> Option<KeyAction> {
    match bytes {
        [0x00, 0x00, 0x00, 0x00] => Some(KeyAction::Disabled),
        [0x00, mods, 0x00, 0x00] if mods.count_ones() == 1 => Some(KeyAction::Standard {
            hid_usage: 0xE0 + mods.trailing_zeros() as u8,
        }),
        [0x00, 0x00, 0x00, usage] => Some(KeyAction::Standard { hid_usage: usage }),
        [0x00, mods, 0x00, usage] if mods != 0 && usage != 0 => Some(KeyAction::ModifierCombo {
            modifiers: mods,
            hid_usage: usage,
        }),
        [0x01, button, _, _] => Some(KeyAction::MouseButton { button }),
        [0x02, 0x00, hi, lo] => Some(KeyAction::Consumer {
            usage_id: u16::from_be_bytes([hi, lo]),
        }),
        [0x03, _, _, slot] => Some(KeyAction::MacroRef {
            macro_id: format!("slot-{slot}"),
        }),
        _ => None,
    }
}

/// Applies bindings for `layer` onto a verified 512-byte matrix block, preserving all untouched slots.
pub fn apply_keymap_layer(
    current: &[u8; MATRIX_LAYER_LEN],
    layer: KeyLayer,
    cfg: &KeymapConfig,
    macro_slots: &BTreeMap<String, u8>,
) -> AulaResult<[u8; MATRIX_LAYER_LEN]> {
    if !matrix_signature_ok(current) {
        return Err(AulaError::ProtocolError(format!(
            "Current device keymap layer {layer:?} lacks valid 00 00 5A A5 signature"
        )));
    }
    let mut next = *current;
    for binding in cfg.bindings.iter().filter(|b| b.layer == layer) {
        if binding.key_id == "fn" {
            return Err(AulaError::ForbiddenCommand(
                "Physical 'fn' key (slot 59) cannot be remapped or disabled".to_string(),
            ));
        }
        let slot = hardware_slot_for_key_id(&binding.key_id).ok_or_else(|| {
            AulaError::ValidationError(format!("Unknown physical key ID '{}'", binding.key_id))
        })?;
        let encoded = encode_key_action(&binding.action, macro_slots)?;
        let off = usize::from(slot) * 4;
        next[off..off + 4].copy_from_slice(&encoded);
    }
    check_matrix_write(current, &next)?;
    Ok(next)
}

/// Final pre-write guard for a 512-byte keymap layer: verifies `00 00 5A A5`, protects Fn, and allows only 87 valid slots.
pub fn check_matrix_write(
    current: &[u8; MATRIX_LAYER_LEN],
    next: &[u8; MATRIX_LAYER_LEN],
) -> AulaResult<()> {
    if !matrix_signature_ok(current) || !matrix_signature_ok(next) {
        return Err(AulaError::ProtocolError(
            "Keymap matrix lacks valid 00 00 5A A5 signature at slot 127".to_string(),
        ));
    }
    let valid_slots = valid_hardware_slots();
    for slot in 0..128u8 {
        let off = usize::from(slot) * 4;
        if current[off..off + 4] != next[off..off + 4] {
            if slot == FN_HARDWARE_SLOT {
                return Err(AulaError::ForbiddenCommand(
                    "Refusing to modify protected physical 'fn' slot (59)".to_string(),
                ));
            }
            if !valid_slots.contains(&slot) {
                return Err(AulaError::ForbiddenCommand(format!(
                    "Refusing to modify non-key matrix slot {slot}"
                )));
            }
        }
    }
    Ok(())
}

/// Extracts non-default user bindings from hardware Base (`0`) and Fn1 (`1`) 512-byte matrices.
pub fn extract_keymap_bindings(
    layer0: &[u8; MATRIX_LAYER_LEN],
    layer1: &[u8; MATRIX_LAYER_LEN],
) -> KeymapConfig {
    let mut bindings = Vec::new();
    for key in tkl_87_ansi_layout() {
        if key.is_function_key {
            continue;
        }
        let off = usize::from(key.matrix_index) * 4;
        if let Some(bytes0) = layer0
            .get(off..off + 4)
            .and_then(|s| <[u8; 4]>::try_from(s).ok())
            && let Some(action0) = decode_key_action(bytes0)
        {
            let expected_default = encode_key_action(
                &KeyAction::Standard {
                    hid_usage: key.default_hid_usage,
                },
                &BTreeMap::new(),
            )
            .ok();
            if expected_default != Some(bytes0) {
                bindings.push(KeyBinding {
                    key_id: key.id.clone(),
                    layer: KeyLayer::Base,
                    action: action0,
                });
            }
        }
        if let Some(bytes1) = layer1
            .get(off..off + 4)
            .and_then(|s| <[u8; 4]>::try_from(s).ok())
            && let Some(action1) = decode_key_action(bytes1)
            && action1 != KeyAction::Disabled
        {
            bindings.push(KeyBinding {
                key_id: key.id.clone(),
                layer: KeyLayer::Fn,
                action: action1,
            });
        }
    }
    KeymapConfig { bindings }
}

/// Parses an existing 4096-byte onboard macro table into raw opaque blobs without discarding unknown events.
pub fn parse_macro_table(buffer: &[u8; MACRO_TABLE_LEN]) -> AulaResult<Vec<Vec<u8>>> {
    if buffer.iter().all(|&b| b == 0) || buffer.iter().all(|&b| b == 0xFF) {
        return Ok(Vec::new());
    }
    let first = usize::from(u16::from_le_bytes([buffer[0], buffer[1]]));
    if first == 0 || !first.is_multiple_of(4) || first / 4 > 200 || first > buffer.len() {
        return Err(AulaError::ProtocolError(
            "Unrecognized onboard macro directory header".to_string(),
        ));
    }
    let mut blobs = Vec::new();
    let mut prev_end = first;
    for entry in buffer[..first].as_chunks::<4>().0 {
        let offset = usize::from(u16::from_le_bytes([entry[0], entry[1]]));
        let length = usize::from(u16::from_le_bytes([entry[2], entry[3]]));
        if offset != prev_end || length == 0 || offset + length > buffer.len() {
            return Err(AulaError::ProtocolError(
                "Invalid macro directory bounds in 4096-byte macro table".to_string(),
            ));
        }
        let blob = &buffer[offset..offset + length];
        let name_len = usize::from(blob[0]);
        if name_len > 60
            || !name_len.is_multiple_of(2)
            || length < 1 + name_len
            || !(length - name_len - 1).is_multiple_of(4)
        {
            return Err(AulaError::ProtocolError(
                "Invalid macro blob framing in 4096-byte macro table".to_string(),
            ));
        }
        blobs.push(blob.to_vec());
        prev_end = offset + length;
    }
    Ok(blobs)
}

/// Encodes a `MacroDefinition` into the F87 Pro binary blob format (`UTF-16LE name` + 4B events).
pub fn encode_macro_blob(mac: &MacroDefinition) -> AulaResult<Vec<u8>> {
    let utf16_name: Vec<u16> = mac.name.encode_utf16().collect();
    if utf16_name.is_empty() || utf16_name.len() > 30 || utf16_name.contains(&0) {
        return Err(AulaError::ValidationError(
            "Macro name must contain 1..=30 UTF-16 units without NUL".to_string(),
        ));
    }
    if mac.steps.is_empty() || mac.steps.len() > 1000 {
        return Err(AulaError::ValidationError(
            "Macro must contain 1..=1000 steps".to_string(),
        ));
    }

    let mut events: Vec<(u8, bool, u32)> = Vec::new();
    let mut pending_delay: u32 = 0;
    let mut pressed = BTreeSet::new();

    for step in &mac.steps {
        match step {
            MacroStep::DelayMs { ms } => {
                pending_delay = pending_delay.saturating_add(u32::from(*ms));
                if pending_delay > 0x000F_FFFF {
                    return Err(AulaError::ValidationError(
                        "Combined macro delay exceeds 1048575 ms limit".to_string(),
                    ));
                }
            }
            MacroStep::KeyDown { hid_usage } => {
                if !matches!(hid_usage, 0x04..=0x73 | 0xE0..=0xE7) {
                    return Err(AulaError::ValidationError(format!(
                        "Unsupported HID usage 0x{hid_usage:02X} in macro"
                    )));
                }
                if !pressed.insert(*hid_usage) {
                    return Err(AulaError::ValidationError(format!(
                        "Macro presses key 0x{hid_usage:02X} twice without release"
                    )));
                }
                if let Some(last) = events.last_mut() {
                    last.2 = pending_delay;
                    pending_delay = 0;
                }
                events.push((*hid_usage, true, 0));
            }
            MacroStep::KeyUp { hid_usage } => {
                if !pressed.remove(hid_usage) {
                    return Err(AulaError::ValidationError(format!(
                        "Macro releases key 0x{hid_usage:02X} without prior KeyDown"
                    )));
                }
                if let Some(last) = events.last_mut() {
                    last.2 = pending_delay;
                    pending_delay = 0;
                }
                events.push((*hid_usage, false, 0));
            }
        }
    }

    if let Some(last) = events.last_mut() {
        last.2 = pending_delay;
    }
    if events.is_empty() {
        return Err(AulaError::ValidationError(
            "Macro must contain at least one KeyDown/KeyUp pair".to_string(),
        ));
    }
    if !pressed.is_empty() {
        return Err(AulaError::ValidationError(
            "Macro must release every pressed key".to_string(),
        ));
    }

    let mut out = Vec::with_capacity(1 + utf16_name.len() * 2 + events.len() * 4);
    out.push((utf16_name.len() * 2) as u8);
    for unit in utf16_name {
        out.extend_from_slice(&unit.to_le_bytes());
    }
    for (key, is_down, delay_ms) in events {
        out.push(0x10 | if is_down { 0x00 } else { 0x80 } | ((delay_ms >> 16) as u8 & 0x0F));
        out.push((delay_ms >> 8) as u8);
        out.push(delay_ms as u8);
        out.push(key);
    }
    Ok(out)
}

/// Decodes a single onboard macro blob back into a `MacroDefinition`.
pub fn decode_macro_blob(blob: &[u8]) -> AulaResult<MacroDefinition> {
    let name_len = usize::from(
        *blob
            .first()
            .ok_or_else(|| AulaError::ProtocolError("Empty macro blob".to_string()))?,
    );
    if name_len == 0
        || name_len > 60
        || !name_len.is_multiple_of(2)
        || blob.len() < 1 + name_len
        || !(blob.len() - 1 - name_len).is_multiple_of(4)
    {
        return Err(AulaError::ProtocolError(
            "Invalid macro blob header or event alignment".to_string(),
        ));
    }
    let units: Vec<u16> = blob[1..1 + name_len]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|b| u16::from_le_bytes([b[0], b[1]]))
        .collect();
    let name = String::from_utf16(&units).map_err(|_| {
        AulaError::ProtocolError("Invalid UTF-16LE macro name in onboard blob".to_string())
    })?;

    let mut steps = Vec::new();
    for ev in blob[1 + name_len..].as_chunks::<4>().0 {
        if ev[0] & 0x70 != 0x10 {
            return Err(AulaError::ProtocolError(
                "Macro blob contains non-keyboard events".to_string(),
            ));
        }
        let is_down = (ev[0] & 0x80) == 0;
        let delay = (u32::from(ev[0] & 0x0F) << 16) | (u32::from(ev[1]) << 8) | u32::from(ev[2]);
        let key = ev[3];
        steps.push(if is_down {
            MacroStep::KeyDown { hid_usage: key }
        } else {
            MacroStep::KeyUp { hid_usage: key }
        });
        if delay > 0 {
            let mut rem = delay;
            while rem > 0 {
                let slice = rem.min(u32::from(u16::MAX)) as u16;
                steps.push(MacroStep::DelayMs { ms: slice });
                rem -= u32::from(slice);
            }
        }
    }

    let id = name
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect::<String>()
        .trim_matches('-')
        .to_string();

    Ok(MacroDefinition {
        id: if id.is_empty() {
            "macro".to_string()
        } else {
            id
        },
        name,
        repeat_mode: MacroRepeatMode::Once,
        steps,
    })
}

/// Inserts or replaces a macro by name in the 4096-byte macro table, preserving all other opaque slots.
/// Returns `(updated_table, assigned_slot_index)`.
pub fn upsert_macro_in_table(
    buffer: &[u8; MACRO_TABLE_LEN],
    mac: &MacroDefinition,
) -> AulaResult<([u8; MACRO_TABLE_LEN], u8)> {
    let mut blobs = parse_macro_table(buffer)?;
    let encoded = encode_macro_blob(mac)?;

    let existing_slot = blobs.iter().position(|b| {
        decode_macro_blob(b)
            .map(|parsed| parsed.name == mac.name)
            .unwrap_or(false)
    });

    let slot = match existing_slot {
        Some(idx) => {
            blobs[idx] = encoded;
            idx
        }
        None => {
            if blobs.len() >= 200 {
                return Err(AulaError::ValidationError(
                    "Onboard macro table is full (max 200 macros)".to_string(),
                ));
            }
            blobs.push(encoded);
            blobs.len() - 1
        }
    };

    let mut offset = blobs.len() * 4;
    let total = offset + blobs.iter().map(Vec::len).sum::<usize>();
    if total > MACRO_TABLE_LEN {
        return Err(AulaError::ValidationError(format!(
            "Macro table overflow: {total} bytes exceeds {MACRO_TABLE_LEN}-byte limit"
        )));
    }

    let mut out = [0u8; MACRO_TABLE_LEN];
    for (idx, blob) in blobs.iter().enumerate() {
        out[idx * 4..idx * 4 + 2].copy_from_slice(&(offset as u16).to_le_bytes());
        out[idx * 4 + 2..idx * 4 + 4].copy_from_slice(&(blob.len() as u16).to_le_bytes());
        out[offset..offset + blob.len()].copy_from_slice(blob);
        offset += blob.len();
    }
    Ok((out, slot as u8))
}

/// Extracts name -> slot index mapping from a 4096-byte macro table.
pub fn macro_slot_map(buffer: &[u8; MACRO_TABLE_LEN]) -> BTreeMap<String, u8> {
    let mut map = BTreeMap::new();
    if let Ok(blobs) = parse_macro_table(buffer) {
        for (idx, blob) in blobs.iter().enumerate() {
            if let Ok(def) = decode_macro_blob(blob) {
                map.insert(def.name, idx as u8);
                map.insert(def.id, idx as u8);
            }
        }
    }
    map
}

fn set_step_col06(classification: AccessMode, bytes: Vec<u8>) -> TransferStep {
    let preview_end = bytes.len().min(24);
    let preview = format!("{} ...", format_hex(&bytes[..preview_end]));
    TransferStep::SetFeature {
        collection_tag: "MI_01&COL06".to_string(),
        report_id: FEATURE_DATA_REPORT_ID,
        length: FEATURE_DATA_REPORT_LEN,
        classification,
        preview_hex: preview,
        bytes,
    }
}

fn get_step_col06() -> TransferStep {
    TransferStep::GetFeature {
        collection_tag: "MI_01&COL06".to_string(),
        report_id: FEATURE_DATA_REPORT_ID,
        length: FEATURE_DATA_REPORT_LEN,
    }
}

/// Builds a validated, deterministic Feature transfer plan for dry-run inspection and audit logs.
pub fn build_plan_for_command(command: &AulaCommand) -> AulaResult<Vec<TransferStep>> {
    match command {
        AulaCommand::RefreshDevice => Ok(Vec::new()),
        AulaCommand::ReadHardwareState => Ok(vec![
            set_step_col06(
                AccessMode::ReadOnly,
                build_read_request(AllowedOpcode::GetIdentity, 1, 6)?,
            ),
            get_step_col06(),
            set_step_col06(
                AccessMode::ReadOnly,
                build_read_request(AllowedOpcode::GetLedConfig, 0, 128)?,
            ),
            get_step_col06(),
            set_step_col06(
                AccessMode::ReadOnly,
                build_read_request(AllowedOpcode::GetRgbPalette, 0, 512)?,
            ),
            get_step_col06(),
            set_step_col06(
                AccessMode::ReadOnly,
                build_read_request(AllowedOpcode::GetMatrix, 0, 512)?,
            ),
            get_step_col06(),
            set_step_col06(
                AccessMode::ReadOnly,
                build_read_request(AllowedOpcode::GetMatrix, 1, 512)?,
            ),
            get_step_col06(),
        ]),
        AulaCommand::PreviewLighting(cfg) | AulaCommand::CommitLighting(cfg) => {
            let _ = effect_to_hw_id(cfg.effect)?;
            let mut steps = vec![
                set_step_col06(
                    AccessMode::ReadOnly,
                    build_read_request(AllowedOpcode::GetIdentity, 1, 6)?,
                ),
                get_step_col06(),
                set_step_col06(
                    AccessMode::ReadOnly,
                    build_read_request(AllowedOpcode::GetLedConfig, 0, 128)?,
                ),
                get_step_col06(),
            ];
            if !cfg.rainbow_mode {
                steps.push(set_step_col06(
                    AccessMode::ReadOnly,
                    build_read_request(AllowedOpcode::GetRgbPalette, 0, 512)?,
                ));
                steps.push(get_step_col06());
                steps.push(set_step_col06(
                    AccessMode::PersistentWrite,
                    build_feature_frame(AllowedOpcode::SetRgbPalette, 0, 1, 0, &[0u8; 512])?,
                ));
            }
            steps.push(set_step_col06(
                AccessMode::PersistentWrite,
                build_feature_frame(AllowedOpcode::SetLedConfig, 0, 1, 0, &[0u8; 128])?,
            ));
            Ok(steps)
        }
        AulaCommand::SetSideLight(_)
        | AulaCommand::SetDebounce(_)
        | AulaCommand::SetSleepTimer(_) => Ok(vec![
            set_step_col06(
                AccessMode::ReadOnly,
                build_read_request(AllowedOpcode::GetIdentity, 1, 6)?,
            ),
            get_step_col06(),
            set_step_col06(
                AccessMode::ReadOnly,
                build_read_request(AllowedOpcode::GetLedConfig, 0, 128)?,
            ),
            get_step_col06(),
            set_step_col06(
                AccessMode::PersistentWrite,
                build_feature_frame(AllowedOpcode::SetLedConfig, 0, 1, 0, &[0u8; 128])?,
            ),
        ]),
        AulaCommand::PreviewPerKey(entries) => {
            let frame = build_volatile_realtime_frame(entries)?;
            Ok(vec![
                set_step_col06(
                    AccessMode::ReadOnly,
                    build_read_request(AllowedOpcode::GetIdentity, 1, 6)?,
                ),
                get_step_col06(),
                set_step_col06(AccessMode::VolatileWrite, frame.to_vec()),
            ])
        }
        AulaCommand::CommitPerKey(_) => Ok(vec![
            set_step_col06(
                AccessMode::ReadOnly,
                build_read_request(AllowedOpcode::GetIdentity, 1, 6)?,
            ),
            get_step_col06(),
            set_step_col06(
                AccessMode::ReadOnly,
                build_read_request(AllowedOpcode::GetPerKey, 0, PER_KEY_BLOCK_LEN as u16)?,
            ),
            get_step_col06(),
            set_step_col06(
                AccessMode::ReadOnly,
                build_read_request(AllowedOpcode::GetLedConfig, 0, 128)?,
            ),
            get_step_col06(),
            set_step_col06(
                AccessMode::PersistentWrite,
                build_feature_frame(
                    AllowedOpcode::SetPerKey,
                    0,
                    1,
                    0,
                    &[0u8; PER_KEY_BLOCK_LEN],
                )?,
            ),
            set_step_col06(
                AccessMode::PersistentWrite,
                build_feature_frame(AllowedOpcode::SetLedConfig, 0, 1, 0, &[0u8; 128])?,
            ),
        ]),
        AulaCommand::ApplyKeymap(cfg) => {
            let mut steps = vec![
                set_step_col06(
                    AccessMode::ReadOnly,
                    build_read_request(AllowedOpcode::GetIdentity, 1, 6)?,
                ),
                get_step_col06(),
            ];
            let has_base =
                cfg.bindings.is_empty() || cfg.bindings.iter().any(|b| b.layer == KeyLayer::Base);
            let has_fn = cfg.bindings.iter().any(|b| b.layer == KeyLayer::Fn);
            for (flag, layer) in [(has_base, 0u8), (has_fn, 1u8)] {
                if flag {
                    steps.push(set_step_col06(
                        AccessMode::ReadOnly,
                        build_read_request(AllowedOpcode::GetMatrix, layer, 512)?,
                    ));
                    steps.push(get_step_col06());
                    steps.push(set_step_col06(
                        AccessMode::PersistentWrite,
                        build_feature_frame(AllowedOpcode::SetMatrix, layer, 1, 0, &[0u8; 512])?,
                    ));
                }
            }
            Ok(steps)
        }
        AulaCommand::ApplyMacro(_) => {
            let mut steps = vec![
                set_step_col06(
                    AccessMode::ReadOnly,
                    build_read_request(AllowedOpcode::GetIdentity, 1, 6)?,
                ),
                get_step_col06(),
            ];
            for chunk in 0..MACRO_CHUNK_COUNT {
                steps.push(set_step_col06(
                    AccessMode::ReadOnly,
                    build_macro_chunk_request(AllowedOpcode::GetMacros, chunk, None)?,
                ));
                steps.push(get_step_col06());
            }
            for chunk in 0..MACRO_CHUNK_COUNT {
                steps.push(set_step_col06(
                    AccessMode::PersistentWrite,
                    build_macro_chunk_request(AllowedOpcode::SetMacros, chunk, Some(&[0u8; 512]))?,
                ));
            }
            Ok(steps)
        }
        AulaCommand::CreateVerifiedBackup | AulaCommand::RestoreVerifiedBackup { .. } => Ok(vec![
            set_step_col06(
                AccessMode::ReadOnly,
                build_read_request(AllowedOpcode::GetIdentity, 1, 6)?,
            ),
            get_step_col06(),
            set_step_col06(
                AccessMode::ReadOnly,
                build_read_request(AllowedOpcode::GetLedConfig, 0, 128)?,
            ),
            get_step_col06(),
            set_step_col06(
                AccessMode::ReadOnly,
                build_read_request(AllowedOpcode::GetRgbPalette, 0, 512)?,
            ),
            get_step_col06(),
            set_step_col06(
                AccessMode::ReadOnly,
                build_read_request(AllowedOpcode::GetMatrix, 0, 512)?,
            ),
            get_step_col06(),
            set_step_col06(
                AccessMode::ReadOnly,
                build_read_request(AllowedOpcode::GetMatrix, 1, 512)?,
            ),
            get_step_col06(),
        ]),
        AulaCommand::ReadFirmwareInfo | AulaCommand::ReadBattery => {
            Err(AulaError::CapabilityNotVerified {
                capability: format!("{:?}", command.required_capability()),
                reason: "Command is unsupported on wired 258A:010C hardware".to_string(),
            })
        }
        AulaCommand::SetPowerConfig(_) => Err(AulaError::UnsupportedInCurrentMode(
            "F87 Pro wired firmware has no independent LED idle timer register; use SetDebounce (0x03) and SetSleepTimer (0x18)".to_string(),
        )),
        AulaCommand::SetPollingRate(_) => Err(AulaError::UnsupportedInCurrentMode(
            "Polling rate modification is unsupported on standard F87/F87 Pro hardware".to_string(),
        )),
        AulaCommand::SetReactiveMode(ReactiveStreamMode::Off) => Ok(Vec::new()),
        AulaCommand::SetReactiveMode(
            ReactiveStreamMode::Music | ReactiveStreamMode::Telemetry,
        ) => {
            let frame = build_volatile_realtime_frame(&[])?;
            Ok(vec![
                set_step_col06(
                    AccessMode::ReadOnly,
                    build_read_request(AllowedOpcode::GetIdentity, 1, 6)?,
                ),
                get_step_col06(),
                set_step_col06(AccessMode::VolatileWrite, frame.to_vec()),
            ])
        }
    }
}

/// Decodes a slot index back to a human-readable key ID if present in the 87-key layout.
pub fn slot_label_for_debug(slot: u8) -> Option<String> {
    key_id_for_hardware_slot(slot)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_led_block() -> [u8; LED_BLOCK_LEN] {
        let mut b = [0u8; LED_BLOCK_LEN];
        b[0x03] = 1; // debounce stage 2
        b[0x0A] = 11; // NeonStream
        b[0x18] = 10; // 5 minutes
        b[0x3A + 2 * 10] = 4; // brightness 4
        b[0x3B + 2 * 10] = (2 << 4) | 7; // speed 2, multicolor
        b[LED_SIG_OFFSET] = 0x5A;
        b[LED_SIG_OFFSET + 1] = 0xA5;
        b
    }

    fn sample_rgb_palette() -> [u8; RGB_PALETTE_LEN] {
        let mut p = [0u8; RGB_PALETTE_LEN];
        p[RGB_SIG_OFFSET] = 0x5A;
        p[RGB_SIG_OFFSET + 1] = 0xA5;
        for seg in 1..=13 {
            let off = seg * 21;
            p[off..off + 3].copy_from_slice(&[255, 0, 0]);
        }
        p
    }

    fn sample_matrix() -> [u8; MATRIX_LAYER_LEN] {
        let mut m = [0u8; MATRIX_LAYER_LEN];
        m[MATRIX_SIG_OFFSET..MATRIX_SIG_OFFSET + 4].copy_from_slice(&[0x00, 0x00, 0x5A, 0xA5]);
        m[59 * 4..59 * 4 + 4].copy_from_slice(&[0x0D, 0x00, 0x00, 0x00]);
        m[9 * 4..9 * 4 + 4].copy_from_slice(&[0x00, 0x00, 0x00, 0x04]);
        m
    }

    #[test]
    fn rejects_malformed_truncated_and_forbidden_frames() {
        assert!(matches!(
            decode_wired_frame(&[]).unwrap_err(),
            AulaError::ProtocolError(_)
        ));
        assert!(matches!(
            decode_wired_frame(&[0x06, 0x04, 0x00]).unwrap_err(),
            AulaError::ProtocolError(_)
        ));
        assert!(matches!(
            decode_wired_frame(&[0x99, 0x01, 0x00, 0x00, 0x00, 0x00]).unwrap_err(),
            AulaError::ProtocolError(_)
        ));

        for forbidden_op in [0x11u8, 0x88u8, 0x8Bu8, 0x8Eu8, 0x91u8, 0xFFu8, 0x99u8] {
            let mut frame = vec![0u8; 520];
            frame[0] = 0x06;
            frame[1] = forbidden_op;
            assert!(matches!(
                decode_wired_frame(&frame).unwrap_err(),
                AulaError::ForbiddenCommand(_)
            ));
            assert!(matches!(
                encode_wired_frame(&WiredReportFrame::Data520(frame)).unwrap_err(),
                AulaError::ForbiddenCommand(_)
            ));
        }
    }

    #[test]
    fn builds_and_parses_verified_520_byte_read_and_write_frames() {
        let req = build_read_request(AllowedOpcode::GetIdentity, 1, 6).unwrap();
        assert_eq!(&req[..8], &[0x06, 0x82, 0x01, 0x00, 0x01, 0x00, 0x06, 0x00]);
        assert!(req[8..].iter().all(|&b| b == 0));

        let mut reply = vec![0u8; 520];
        reply[..8].copy_from_slice(&[0x06, 0x82, 0x01, 0x00, 0x01, 0x00, 0x06, 0x00]);
        reply[8..14].copy_from_slice(&F87PRO_IDENTITY_FINGERPRINT);
        let id = parse_feature_response(&reply, 0x82, 6).unwrap();
        assert_eq!(identify_model(&id), Some(AulaModelVariant::F87Pro));
        assert_eq!(
            identify_model(&F87PRO_ALT_IDENTITY_FINGERPRINT),
            Some(AulaModelVariant::F87Pro)
        );
        assert_eq!(
            identify_model(&F87_IDENTITY_FINGERPRINT),
            Some(AulaModelVariant::F87)
        );
    }

    #[test]
    fn led_block_mutations_preserve_unrelated_bytes_and_reject_corrupt_signatures() {
        let original = sample_led_block();
        let mut next = apply_lighting_to_led_block(
            &original,
            &LightingConfig {
                effect: LightingEffect::Static,
                brightness: 3,
                speed: 1,
                direction: crate::model::LightingDirection::LeftToRight,
                primary_color: RgbColor {
                    r: 10,
                    g: 20,
                    b: 30,
                },
                rainbow_mode: false,
            },
        )
        .unwrap();
        next = apply_debounce_to_led_block(&next, 4).unwrap();
        next = apply_sleep_minutes_to_led_block(&next, 15).unwrap();

        let parsed = parse_led_block(&next).unwrap();
        assert_eq!(parsed.effect, LightingEffect::Static);
        assert_eq!(parsed.brightness, 3);
        assert_eq!(parsed.speed, 1);
        assert_eq!(parsed.color_index, 0);
        assert_eq!(parsed.debounce_stage, 4);
        assert_eq!(parsed.sleep_minutes, 15);

        let mut bad_sig = original;
        bad_sig[LED_SIG_OFFSET] = 0x00;
        assert!(apply_debounce_to_led_block(&bad_sig, 2).is_err());

        let mut rogue = original;
        rogue[0x20] = 0x77;
        assert!(matches!(
            check_led_write(&original, &rogue).unwrap_err(),
            AulaError::ForbiddenCommand(_)
        ));
    }

    #[test]
    fn rgb_palette_updates_segments_1_to_13_only_and_guards_signature() {
        let original = sample_rgb_palette();
        let updated = apply_primary_color_to_palette(
            &original,
            RgbColor {
                r: 0,
                g: 180,
                b: 255,
            },
        )
        .unwrap();
        assert_eq!(
            read_palette_color(&updated, 1, 0),
            Some(RgbColor {
                r: 0,
                g: 180,
                b: 255
            })
        );
        assert_eq!(
            read_palette_color(&updated, 13, 0),
            Some(RgbColor {
                r: 0,
                g: 180,
                b: 255
            })
        );
        assert!(updated[..21].iter().all(|&b| b == 0));

        let mut bad = updated;
        bad[0] = 0x12;
        assert!(matches!(
            check_rgb_write(&original, &bad).unwrap_err(),
            AulaError::ForbiddenCommand(_)
        ));
    }

    #[test]
    fn keymap_matrix_writes_only_valid_non_fn_slots_and_protects_fn() {
        let original = sample_matrix();
        let cfg = KeymapConfig {
            bindings: vec![KeyBinding {
                key_id: "a".to_string(),
                layer: KeyLayer::Base,
                action: KeyAction::ModifierCombo {
                    modifiers: 0x01,
                    hid_usage: 0x06,
                },
            }],
        };
        let next = apply_keymap_layer(&original, KeyLayer::Base, &cfg, &BTreeMap::new()).unwrap();
        assert_eq!(&next[9 * 4..9 * 4 + 4], &[0x00, 0x01, 0x00, 0x06]);
        assert_eq!(&next[59 * 4..59 * 4 + 4], &original[59 * 4..59 * 4 + 4]);

        let mut rogue = original;
        rogue[59 * 4] = 0x00;
        assert!(matches!(
            check_matrix_write(&original, &rogue).unwrap_err(),
            AulaError::ForbiddenCommand(_)
        ));
    }

    #[test]
    fn macro_table_roundtrips_utf16_and_preserves_existing_opaque_slots() {
        let mac = MacroDefinition {
            id: "copy".to_string(),
            name: "Copy".to_string(),
            repeat_mode: MacroRepeatMode::Once,
            steps: vec![
                MacroStep::KeyDown { hid_usage: 0x06 },
                MacroStep::DelayMs { ms: 25 },
                MacroStep::KeyUp { hid_usage: 0x06 },
            ],
        };
        let (table, slot) = upsert_macro_in_table(&[0u8; MACRO_TABLE_LEN], &mac).unwrap();
        assert_eq!(slot, 0);
        let blobs = parse_macro_table(&table).unwrap();
        assert_eq!(blobs.len(), 1);
        let decoded = decode_macro_blob(&blobs[0]).unwrap();
        assert_eq!(decoded.name, "Copy");
        assert_eq!(decoded.steps, mac.steps);
    }

    #[test]
    fn side_light_rmw_mutates_only_0x12_to_0x15_and_checks_bounds() {
        let original = sample_led_block();
        let next = apply_side_light_to_led_block(
            &original,
            &SideLightConfig {
                mode: SideLightMode::Static,
                brightness: 2,
                speed: 1,
                color: RgbColor { r: 255, g: 0, b: 0 },
            },
        )
        .unwrap();
        assert_eq!(&next[0x12..=0x15], &[3, 0, 2, 1]);
        for idx in 0..LED_BLOCK_LEN {
            if !(0x12..=0x15).contains(&idx) {
                assert_eq!(next[idx], original[idx], "unexpected change at 0x{idx:02X}");
            }
        }
        let parsed = parse_led_block(&next).unwrap();
        assert_eq!(parsed.side_mode, SideLightMode::Static);
        assert_eq!(parsed.side_brightness, 2);
        assert_eq!(parsed.side_speed, 1);
        assert_eq!(parsed.side_color_index, 0);

        let mut bad_mode = original;
        bad_mode[0x12] = 9;
        assert!(check_led_write(&original, &bad_mode).is_err());

        assert!(
            apply_side_light_to_led_block(
                &original,
                &SideLightConfig {
                    brightness: 5,
                    ..Default::default()
                }
            )
            .is_err()
        );
    }

    #[test]
    fn per_key_planar_codec_updates_valid_slots_preserves_6b_tail_and_guards_non_key_slots() {
        let mut original = vec![0u8; PER_KEY_BLOCK_LEN];
        original[378..384].copy_from_slice(&[0x11, 0x22, 0x33, 0x44, 0x55, 0x66]);
        let entries = vec![
            PerKeyColorEntry {
                key_id: "esc".to_string(),
                color: RgbColor { r: 255, g: 0, b: 0 },
            },
            PerKeyColorEntry {
                key_id: "a".to_string(),
                color: RgbColor { r: 0, g: 255, b: 0 },
            },
        ];
        let next = apply_per_key_colors(&original, &entries).unwrap();
        assert_eq!(next[0], 255);
        assert_eq!(next[PER_KEY_PLANE_LEN + 9], 255);
        assert_eq!(&next[378..384], &original[378..384]);

        let extracted = extract_per_key_colors(&next).unwrap();
        assert_eq!(extracted.len(), 87);
        assert_eq!(
            extracted.iter().find(|e| e.key_id == "esc").unwrap().color,
            RgbColor { r: 255, g: 0, b: 0 }
        );
        assert_eq!(
            extracted.iter().find(|e| e.key_id == "a").unwrap().color,
            RgbColor { r: 0, g: 255, b: 0 }
        );

        let mut rogue_tail = original.clone();
        rogue_tail[380] = 0x99;
        assert!(matches!(
            check_per_key_write(&original, &rogue_tail).unwrap_err(),
            AulaError::ForbiddenCommand(_)
        ));

        let mut non_key_slot = original.clone();
        non_key_slot[120] = 0xFF;
        assert!(matches!(
            check_per_key_write(&original, &non_key_slot).unwrap_err(),
            AulaError::ForbiddenCommand(_)
        ));
    }

    #[test]
    fn volatile_realtime_frame_enforces_fixed_0x08_header_and_matrix_offsets() {
        let frame = build_volatile_realtime_frame(&[
            PerKeyColorEntry {
                key_id: "esc".to_string(),
                color: RgbColor { r: 255, g: 0, b: 0 },
            },
            PerKeyColorEntry {
                key_id: "a".to_string(),
                color: RgbColor { r: 0, g: 255, b: 0 },
            },
        ])
        .unwrap();
        assert_eq!(frame[..8], WIRED_LIVE_HEADER);
        assert_eq!(&frame[8..11], &[255, 0, 0]);
        assert_eq!(&frame[8 + 9 * 3..8 + 9 * 3 + 3], &[0, 255, 0]);
    }
}
