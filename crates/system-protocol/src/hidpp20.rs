//! Pure Logitech HID++ 2.0 protocol framing, response validation, and feature codecs.
//!
//! Derived from Logitech's public HID++ 2.0 specification (`Logitech/cpg-docs`).
//! Contains zero GPL code, zero OS handles, and zero transport I/O.

use serde::{Deserialize, Serialize};
use system_core::{Result, SystemCoreError};

pub const LOGITECH_VID: u16 = 0x046D;
pub const K380S_BLE_PID: u16 = 0xB377;
pub const LOGI_BOLT_RECEIVER_PID: u16 = 0xC548;

pub const HIDPP_SHORT_REPORT_ID: u8 = 0x10;
pub const HIDPP_SHORT_LEN: usize = 7;
pub const HIDPP_LONG_REPORT_ID: u8 = 0x11;
pub const HIDPP_LONG_LEN: usize = 20;

pub const HIDPP_DIRECT_DEVICE_INDEX: u8 = 0xFF;
pub const HIDPP_BOLT_SLOT_MIN: u8 = 0x01;
pub const HIDPP_BOLT_SLOT_MAX: u8 = 0x06;

pub const FEAT_ROOT: u16 = 0x0000;
pub const FEAT_FEATURE_SET: u16 = 0x0001;
pub const FEAT_FW_INFO: u16 = 0x0003;
pub const FEAT_DEVICE_NAME: u16 = 0x0005;
pub const FEAT_UNIFIED_BATTERY: u16 = 0x1004;
pub const FEAT_CHANGE_HOST: u16 = 0x1814;
pub const FEAT_HOSTS_INFO: u16 = 0x1815;
pub const FEAT_REPROG_CONTROLS_V4: u16 = 0x1B04;
pub const FEAT_ADJUSTABLE_DPI: u16 = 0x2201;
pub const FEAT_FN_INVERSION: u16 = 0x40A0;
pub const FEAT_FN_INVERSION_V2: u16 = 0x40A2;
pub const FEAT_FN_INVERSION_MULTI_HOST: u16 = 0x40A3;
pub const FEAT_DISABLE_KEYS: u16 = 0x4521;
pub const FEAT_MULTIPLATFORM: u16 = 0x4531;

/// Decoded HID++ 2.0 (or error) packet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HidppPacket {
    pub report_id: u8,
    pub device_index: u8,
    pub feature_index: u8,
    pub function_id: u8,
    pub sw_id: u8,
    pub params: Vec<u8>,
}

impl HidppPacket {
    /// Builds a 20-byte HID++ 2.0 Long Report (`0x11`).
    #[must_use]
    pub fn new_long(
        device_index: u8,
        feature_index: u8,
        function_id: u8,
        sw_id: u8,
        params: &[u8],
    ) -> [u8; HIDPP_LONG_LEN] {
        let mut buf = [0u8; HIDPP_LONG_LEN];
        buf[0] = HIDPP_LONG_REPORT_ID;
        buf[1] = device_index;
        buf[2] = feature_index;
        buf[3] = ((function_id & 0x0F) << 4) | (sw_id & 0x0F);
        let copy_len = params.len().min(HIDPP_LONG_LEN - 4);
        buf[4..4 + copy_len].copy_from_slice(&params[..copy_len]);
        buf
    }

    /// Builds a 7-byte HID++ 2.0 Short Report (`0x10`).
    #[must_use]
    pub fn new_short(
        device_index: u8,
        feature_index: u8,
        function_id: u8,
        sw_id: u8,
        params: &[u8],
    ) -> [u8; HIDPP_SHORT_LEN] {
        let mut buf = [0u8; HIDPP_SHORT_LEN];
        buf[0] = HIDPP_SHORT_REPORT_ID;
        buf[1] = device_index;
        buf[2] = feature_index;
        buf[3] = ((function_id & 0x0F) << 4) | (sw_id & 0x0F);
        let copy_len = params.len().min(HIDPP_SHORT_LEN - 4);
        buf[4..4 + copy_len].copy_from_slice(&params[..copy_len]);
        buf
    }

    /// Parses a raw HID++ 2.0 response/notification report (Short `0x10` or Long `0x11`).
    pub fn parse(raw: &[u8]) -> Result<Self> {
        if raw.len() < HIDPP_SHORT_LEN {
            return Err(SystemCoreError::ProtocolError(format!(
                "Truncated HID++ packet: {} bytes",
                raw.len()
            )));
        }
        let report_id = raw[0];
        match report_id {
            HIDPP_SHORT_REPORT_ID => {
                if raw.len() < HIDPP_SHORT_LEN {
                    return Err(SystemCoreError::ProtocolError(
                        "Short HID++ report requires at least 7 bytes".to_string(),
                    ));
                }
            }
            HIDPP_LONG_REPORT_ID => {
                if raw.len() < HIDPP_LONG_LEN {
                    return Err(SystemCoreError::ProtocolError(format!(
                        "Long HID++ report requires 20 bytes, got {}",
                        raw.len()
                    )));
                }
            }
            other => {
                return Err(SystemCoreError::ProtocolError(format!(
                    "Unexpected HID++ report ID 0x{other:02X}"
                )));
            }
        }

        let expected_len = if report_id == HIDPP_SHORT_REPORT_ID {
            HIDPP_SHORT_LEN
        } else {
            HIDPP_LONG_LEN
        };

        Ok(Self {
            report_id,
            device_index: raw[1],
            feature_index: raw[2],
            function_id: (raw[3] >> 4) & 0x0F,
            sw_id: raw[3] & 0x0F,
            params: raw[4..expected_len].to_vec(),
        })
    }

    /// ReprogControlsV4 event 0 is a snapshot of four special-key CIDs.
    /// Only expose the state of the single control explicitly selected by the owner.
    pub fn shortcut_pressed(&self, address: u8, feature: u8, cid: u16) -> Option<bool> {
        if self.report_id != HIDPP_LONG_REPORT_ID
            || self.sw_id != 0
            || self.function_id != 0
            || self.feature_index != feature
            || self.params.len() < 8
            || cid == 0
            || !(self.device_index == address
                || (matches!(address, 0 | 255) && matches!(self.device_index, 0 | 255)))
        {
            return None;
        }
        Some(
            self.params[..8]
                .as_chunks::<2>()
                .0
                .iter()
                .any(|p| *p == cid.to_be_bytes()),
        )
    }
    /// Checks whether this packet is an unsolicited device notification (software ID zero).
    #[must_use]
    pub fn is_notification(&self) -> bool {
        self.sw_id == 0
    }

    /// Extracts HID++ 2.0 (`0xFF`) or HID++ 1.0 (`0x8F`) error code if this packet is an error reply.
    #[must_use]
    pub fn as_hidpp_error(&self) -> Option<(u8, &'static str)> {
        if self.feature_index == 0xFF && self.params.len() >= 2 {
            let err_code = self.params[1];
            return Some((err_code, hidpp20_error_name(err_code)));
        }
        if self.feature_index == 0x8F && self.params.len() >= 2 {
            let err_code = self.params[1];
            return Some((err_code, "HID++ 1.0 error"));
        }
        None
    }
}

#[must_use]
pub fn hidpp20_error_name(code: u8) -> &'static str {
    match code {
        0x00 => "NoError",
        0x01 => "Unknown",
        0x02 => "InvalidArgument",
        0x03 => "OutOfRange",
        0x04 => "HardwareError",
        0x05 => "LogitechInternal",
        0x06 => "InvalidFeatureIndex",
        0x07 => "InvalidFunctionId",
        0x08 => "Busy",
        0x09 => "Unsupported",
        0x0B => "ResourceError",
        _ => "UnknownErrorCode",
    }
}

// ---------------------------------------------------------------------------
// 0x0000 Root & 0x0001 FeatureSet
// ---------------------------------------------------------------------------

#[must_use]
pub fn build_root_get_feature(
    device_index: u8,
    sw_id: u8,
    feature_id: u16,
) -> [u8; HIDPP_LONG_LEN] {
    let bytes = feature_id.to_be_bytes();
    HidppPacket::new_long(device_index, 0x00, 0x00, sw_id, &[bytes[0], bytes[1], 0x00])
}

#[must_use]
pub fn parse_root_get_feature(pkt: &HidppPacket) -> Option<(u8, u8, u8)> {
    if pkt.params.len() < 3 {
        return None;
    }
    let idx = pkt.params[0];
    if idx == 0 {
        None
    } else {
        Some((idx, pkt.params[1], pkt.params[2]))
    }
}

#[must_use]
pub fn build_root_ping(device_index: u8, sw_id: u8, ping_byte: u8) -> [u8; HIDPP_LONG_LEN] {
    HidppPacket::new_long(device_index, 0x00, 0x01, sw_id, &[0x00, 0x00, ping_byte])
}

#[must_use]
pub fn parse_root_ping(pkt: &HidppPacket) -> Option<(u8, u8, u8)> {
    if pkt.params.len() < 3 {
        return None;
    }
    Some((pkt.params[0], pkt.params[1], pkt.params[2]))
}

#[must_use]
pub fn build_feature_set_get_count(
    device_index: u8,
    feature_set_idx: u8,
    sw_id: u8,
) -> [u8; HIDPP_LONG_LEN] {
    HidppPacket::new_long(device_index, feature_set_idx, 0x00, sw_id, &[])
}

#[must_use]
pub fn build_feature_set_get_id(
    device_index: u8,
    feature_set_idx: u8,
    sw_id: u8,
    entry_index: u8,
) -> [u8; HIDPP_LONG_LEN] {
    HidppPacket::new_long(device_index, feature_set_idx, 0x01, sw_id, &[entry_index])
}

#[must_use]
pub fn parse_feature_set_id(pkt: &HidppPacket) -> Option<(u16, u8, u8)> {
    if pkt.params.len() < 4 {
        return None;
    }
    let feat_id = u16::from_be_bytes([pkt.params[0], pkt.params[1]]);
    Some((feat_id, pkt.params[2], pkt.params[3]))
}

// ---------------------------------------------------------------------------
// 0x0003 FirmwareInfo & 0x0005 DeviceName
// ---------------------------------------------------------------------------

#[must_use]
pub fn build_fw_get_device_info(device_index: u8, fw_idx: u8, sw_id: u8) -> [u8; HIDPP_LONG_LEN] {
    HidppPacket::new_long(device_index, fw_idx, 0x00, sw_id, &[])
}

#[must_use]
pub fn build_fw_get_entity_info(
    device_index: u8,
    fw_idx: u8,
    sw_id: u8,
    entity_idx: u8,
) -> [u8; HIDPP_LONG_LEN] {
    HidppPacket::new_long(device_index, fw_idx, 0x01, sw_id, &[entity_idx])
}

#[must_use]
pub fn parse_fw_entity_info(pkt: &HidppPacket) -> Option<String> {
    if pkt.params.len() < 11 {
        return None;
    }
    let entity_type = match pkt.params[0] {
        0 => "FW",
        1 => "Bootloader",
        2 => "HW",
        3 => "SoftDevice",
        _ => "Entity",
    };
    let prefix: String = pkt.params[1..4]
        .iter()
        .copied()
        .filter(|b| b.is_ascii_graphic())
        .map(char::from)
        .collect();
    // Entity versions and builds are separate two-byte packed BCD fields.
    let field = |a: u8, b: u8| {
        let digits = [a >> 4, a & 15, b >> 4, b & 15];
        if digits.iter().all(|&d| d < 10) {
            digits.into_iter().fold(0u16, |v, d| v * 10 + u16::from(d))
        } else {
            u16::from_be_bytes([a, b])
        }
    };
    let v = field(pkt.params[4], pkt.params[5]);
    let build = field(pkt.params[6], pkt.params[7]);
    Some(format!(
        "{entity_type} {prefix} {}.{:02} build {build}",
        v / 100,
        v % 100
    ))
}

#[must_use]
pub fn build_device_name_get_length(
    device_index: u8,
    name_idx: u8,
    sw_id: u8,
) -> [u8; HIDPP_LONG_LEN] {
    HidppPacket::new_long(device_index, name_idx, 0x00, sw_id, &[])
}

#[must_use]
pub fn build_device_name_get_chunk(
    device_index: u8,
    name_idx: u8,
    sw_id: u8,
    offset: u8,
) -> [u8; HIDPP_LONG_LEN] {
    HidppPacket::new_long(device_index, name_idx, 0x01, sw_id, &[offset])
}

// ---------------------------------------------------------------------------
// 0x1004 Unified Battery
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HidppChargingStatus {
    Discharging,
    Charging,
    AlmostFull,
    Full,
    SlowCharging,
    InvalidBattery,
    ThermalError,
    ChargingError,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HidppUnifiedBattery {
    pub percent: Option<u8>,
    pub level_flags: u8,
    pub charging_status: HidppChargingStatus,
}

#[must_use]
pub fn build_unified_battery_get_status(
    device_index: u8,
    batt_idx: u8,
    sw_id: u8,
) -> [u8; HIDPP_LONG_LEN] {
    HidppPacket::new_long(device_index, batt_idx, 0x01, sw_id, &[])
}

#[must_use]
pub fn parse_unified_battery_status(pkt: &HidppPacket) -> Option<HidppUnifiedBattery> {
    if pkt.params.len() < 3 {
        return None;
    }
    let raw_pct = pkt.params[0];
    let percent = if raw_pct <= 100 { Some(raw_pct) } else { None };
    let level_flags = pkt.params[1];
    let charging_status = match pkt.params[2] {
        0 => HidppChargingStatus::Discharging,
        1 => HidppChargingStatus::Charging,
        2 => HidppChargingStatus::AlmostFull,
        3 => HidppChargingStatus::Full,
        4 => HidppChargingStatus::SlowCharging,
        5 => HidppChargingStatus::InvalidBattery,
        6 => HidppChargingStatus::ThermalError,
        7 => HidppChargingStatus::ChargingError,
        _ => HidppChargingStatus::Unknown,
    };
    Some(HidppUnifiedBattery {
        percent,
        level_flags,
        charging_status,
    })
}

// ---------------------------------------------------------------------------
// 0x1814 ChangeHost & 0x1815 HostsInfo
// ---------------------------------------------------------------------------

#[must_use]
pub fn build_change_host_get_info(
    device_index: u8,
    host_idx: u8,
    sw_id: u8,
) -> [u8; HIDPP_LONG_LEN] {
    HidppPacket::new_long(device_index, host_idx, 0x00, sw_id, &[])
}

#[must_use]
pub fn parse_change_host_info(pkt: &HidppPacket) -> Option<(u8, u8)> {
    if pkt.params.len() < 2 || !(1..=6).contains(&pkt.params[0]) || pkt.params[1] >= pkt.params[0] {
        return None;
    }
    Some((pkt.params[0], pkt.params[1]))
}

#[must_use]
pub fn build_change_host_set(
    device_index: u8,
    host_idx: u8,
    sw_id: u8,
    target_host: u8,
) -> [u8; HIDPP_LONG_LEN] {
    HidppPacket::new_long(device_index, host_idx, 0x01, sw_id, &[target_host])
}

#[must_use]
pub fn build_hosts_info_get_host_descriptor(
    device_index: u8,
    info_idx: u8,
    sw_id: u8,
    host_slot: u8,
) -> [u8; HIDPP_LONG_LEN] {
    HidppPacket::new_long(device_index, info_idx, 0x01, sw_id, &[host_slot])
}

#[must_use]
pub fn build_hosts_info_get_friendly_name(
    device_index: u8,
    info_idx: u8,
    sw_id: u8,
    host_slot: u8,
    byte_offset: u8,
) -> [u8; HIDPP_LONG_LEN] {
    HidppPacket::new_long(
        device_index,
        info_idx,
        0x03,
        sw_id,
        &[host_slot, byte_offset],
    )
}

// ---------------------------------------------------------------------------
// 0x40A3 FnInversionMultiHost (and 0x40A0 / 0x40A2 fallback)
// ---------------------------------------------------------------------------

#[must_use]
pub fn build_fn_inversion_get(
    device_index: u8,
    fn_idx: u8,
    sw_id: u8,
    feature_id: u16,
    host_index: u8,
) -> [u8; HIDPP_LONG_LEN] {
    if feature_id == FEAT_FN_INVERSION_MULTI_HOST {
        HidppPacket::new_long(device_index, fn_idx, 0x00, sw_id, &[host_index])
    } else {
        HidppPacket::new_long(device_index, fn_idx, 0x00, sw_id, &[])
    }
}

#[must_use]
pub fn parse_fn_inversion_state(pkt: &HidppPacket, feature_id: u16) -> Option<(u8, bool, bool)> {
    if feature_id == FEAT_FN_INVERSION_MULTI_HOST {
        if pkt.params.len() < 3 || pkt.params[1] > 1 || pkt.params[2] > 1 {
            return None;
        }
        Some((pkt.params[0], pkt.params[1] != 0, pkt.params[2] != 0))
    } else {
        if pkt.params.is_empty() {
            return None;
        }
        let inverted = (pkt.params[0] & 0x01) != 0;
        let default_inv = pkt.params.get(1).is_some_and(|b| (*b & 0x01) != 0);
        Some((0, inverted, default_inv))
    }
}

#[must_use]
pub fn build_fn_inversion_set(
    device_index: u8,
    fn_idx: u8,
    sw_id: u8,
    feature_id: u16,
    host_index: u8,
    fn_inverted: bool,
) -> [u8; HIDPP_LONG_LEN] {
    let val = u8::from(fn_inverted);
    if feature_id == FEAT_FN_INVERSION_MULTI_HOST {
        HidppPacket::new_long(device_index, fn_idx, 0x01, sw_id, &[host_index, val])
    } else {
        HidppPacket::new_long(device_index, fn_idx, 0x01, sw_id, &[val])
    }
}

// ---------------------------------------------------------------------------
// 0x4531 MultiPlatform (OS Layout Mode)
// ---------------------------------------------------------------------------

#[must_use]
pub fn build_multiplatform_get_feature_infos(
    device_index: u8,
    mp_idx: u8,
    sw_id: u8,
) -> [u8; HIDPP_LONG_LEN] {
    HidppPacket::new_long(device_index, mp_idx, 0x00, sw_id, &[])
}

#[must_use]
pub fn build_multiplatform_get_platform(
    device_index: u8,
    mp_idx: u8,
    sw_id: u8,
    host_index: u8,
) -> [u8; HIDPP_LONG_LEN] {
    HidppPacket::new_long(device_index, mp_idx, 0x01, sw_id, &[host_index])
}

#[must_use]
pub fn build_multiplatform_set_platform(
    device_index: u8,
    mp_idx: u8,
    sw_id: u8,
    host_index: u8,
    os_platform_index: u8,
) -> [u8; HIDPP_LONG_LEN] {
    HidppPacket::new_long(
        device_index,
        mp_idx,
        0x03,
        sw_id,
        &[host_index, os_platform_index],
    )
}

// ---------------------------------------------------------------------------
// 0x4521 DisableKeys
// ---------------------------------------------------------------------------

#[must_use]
pub fn build_disable_keys_get_capabilities(
    device_index: u8,
    dk_idx: u8,
    sw_id: u8,
) -> [u8; HIDPP_LONG_LEN] {
    HidppPacket::new_long(device_index, dk_idx, 0x00, sw_id, &[])
}

#[must_use]
pub fn build_disable_keys_get_state(
    device_index: u8,
    dk_idx: u8,
    sw_id: u8,
) -> [u8; HIDPP_LONG_LEN] {
    HidppPacket::new_long(device_index, dk_idx, 0x01, sw_id, &[])
}

#[must_use]
pub fn build_disable_keys_set_state(
    device_index: u8,
    dk_idx: u8,
    sw_id: u8,
    mask: u8,
) -> [u8; HIDPP_LONG_LEN] {
    HidppPacket::new_long(device_index, dk_idx, 0x02, sw_id, &[mask])
}

// ---------------------------------------------------------------------------
// 0x1B04 ReprogControlsV4 (Shortcut Customization & Software Diversion)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HidppControlInfo {
    pub control_id: u16,
    pub task_id: u16,
    pub flags: u8,
    pub divertable: bool,
    pub remappable: bool,
    pub fn_key: bool,
    pub position: u8,
    pub group: u8,
    pub group_mask: u8,
}

#[must_use]
pub fn build_reprog_get_count(device_index: u8, rc_idx: u8, sw_id: u8) -> [u8; HIDPP_LONG_LEN] {
    HidppPacket::new_long(device_index, rc_idx, 0x00, sw_id, &[])
}

#[must_use]
pub fn build_reprog_get_cid_info(
    device_index: u8,
    rc_idx: u8,
    sw_id: u8,
    index: u8,
) -> [u8; HIDPP_LONG_LEN] {
    HidppPacket::new_long(device_index, rc_idx, 0x01, sw_id, &[index])
}

#[must_use]
pub fn parse_reprog_cid_info(pkt: &HidppPacket) -> Option<HidppControlInfo> {
    if pkt.params.len() < 9 {
        return None;
    }
    let control_id = u16::from_be_bytes([pkt.params[0], pkt.params[1]]);
    let task_id = u16::from_be_bytes([pkt.params[2], pkt.params[3]]);
    let flags = pkt.params[4];
    Some(HidppControlInfo {
        control_id,
        task_id,
        flags,
        divertable: (flags & 0x20) != 0,
        remappable: flags & 0x10 != 0 && pkt.params[7] != 0,
        fn_key: (flags & 0x02) != 0,
        position: pkt.params[5],
        group: pkt.params[6],
        group_mask: pkt.params[7],
    })
}

#[must_use]
pub fn build_reprog_get_cid_reporting(
    device_index: u8,
    rc_idx: u8,
    sw_id: u8,
    control_id: u16,
) -> [u8; HIDPP_LONG_LEN] {
    let cid = control_id.to_be_bytes();
    HidppPacket::new_long(device_index, rc_idx, 0x02, sw_id, &[cid[0], cid[1]])
}

#[must_use]
pub fn build_reprog_set_cid_reporting(
    device_index: u8,
    rc_idx: u8,
    sw_id: u8,
    control_id: u16,
    divert: bool,
    persist: bool,
    remap_cid: Option<u16>,
) -> [u8; HIDPP_LONG_LEN] {
    let cid = control_id.to_be_bytes();
    let mut flags = if remap_cid.is_some() && !divert {
        0
    } else {
        0x02u8
    }; // Keep diversion untouched for remaps.
    if divert {
        flags |= 0x01;
    }
    if persist {
        flags |= 0x08 | 0x04; // pvalid + persist
    }
    let [r0, r1] = remap_cid.unwrap_or(0).to_be_bytes();
    HidppPacket::new_long(
        device_index,
        rc_idx,
        0x03,
        sw_id,
        &[cid[0], cid[1], flags, r0, r1],
    )
}

// ---------------------------------------------------------------------------
// 0x2201 AdjustableDpi
// ---------------------------------------------------------------------------

#[must_use]
pub fn build_dpi_get_sensor_count(
    device_index: u8,
    dpi_idx: u8,
    sw_id: u8,
) -> [u8; HIDPP_LONG_LEN] {
    HidppPacket::new_long(device_index, dpi_idx, 0x00, sw_id, &[])
}

#[must_use]
pub fn build_dpi_get_sensor_dpi_list(
    device_index: u8,
    dpi_idx: u8,
    sw_id: u8,
    sensor_idx: u8,
) -> [u8; HIDPP_LONG_LEN] {
    HidppPacket::new_long(device_index, dpi_idx, 0x01, sw_id, &[sensor_idx])
}

#[must_use]
pub fn parse_dpi_list(pkt: &HidppPacket) -> Vec<u16> {
    if pkt.params.len() < 3 {
        return Vec::new();
    }
    let mut dpis = Vec::new();
    let mut i = 1;
    while i + 1 < pkt.params.len() {
        let v = u16::from_be_bytes([pkt.params[i], pkt.params[i + 1]]);
        if v == 0 {
            break;
        }
        if (v & 0xE000) == 0xE000 && i >= 3 && !dpis.is_empty() {
            // Range step marker: (v & 0x1FFF) is step between previous and next DPI
            let step = (v & 0x1FFF).max(50);
            if let (Some(&min_dpi), Some(next_raw)) = (
                dpis.last(),
                pkt.params
                    .get(i + 2..i + 4)
                    .map(|b| u16::from_be_bytes([b[0], b[1]])),
            ) && next_raw > min_dpi
            {
                let mut cur = min_dpi.saturating_add(step);
                while cur <= next_raw && dpis.len() < 64 {
                    dpis.push(cur);
                    cur = cur.saturating_add(step);
                }
                i += 4;
                continue;
            }
        }
        dpis.push(v);
        i += 2;
    }
    dpis
}

#[must_use]
pub fn build_dpi_get_sensor_dpi(
    device_index: u8,
    dpi_idx: u8,
    sw_id: u8,
    sensor_idx: u8,
) -> [u8; HIDPP_LONG_LEN] {
    HidppPacket::new_long(device_index, dpi_idx, 0x02, sw_id, &[sensor_idx])
}

#[must_use]
pub fn parse_sensor_dpi(pkt: &HidppPacket) -> Option<(u16, u16)> {
    if pkt.params.len() < 5 {
        return None;
    }
    let current = u16::from_be_bytes([pkt.params[1], pkt.params[2]]);
    let default_dpi = u16::from_be_bytes([pkt.params[3], pkt.params[4]]);
    Some((current, default_dpi))
}

#[must_use]
pub fn build_dpi_set_sensor_dpi(
    device_index: u8,
    dpi_idx: u8,
    sw_id: u8,
    sensor_idx: u8,
    dpi: u16,
) -> [u8; HIDPP_LONG_LEN] {
    let bytes = dpi.to_be_bytes();
    HidppPacket::new_long(
        device_index,
        dpi_idx,
        0x03,
        sw_id,
        &[sensor_idx, bytes[0], bytes[1]],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_short_long_and_error_packets_and_flags_notifications() {
        let long_req = build_root_get_feature(0xFF, 0x03, FEAT_FN_INVERSION_MULTI_HOST);
        let parsed = HidppPacket::parse(&long_req).unwrap();
        assert_eq!(parsed.report_id, HIDPP_LONG_REPORT_ID);
        assert_eq!(parsed.device_index, 0xFF);
        assert_eq!(parsed.sw_id, 0x03);
        assert!(!parsed.is_notification());
        assert!(parsed.as_hidpp_error().is_none());

        let notif = HidppPacket::new_long(0x01, 0x05, 0x00, 0x00, &[0x01]);
        assert!(HidppPacket::parse(&notif).unwrap().is_notification());

        let err_pkt = HidppPacket::new_long(0xFF, 0xFF, 0x00, 0x02, &[0x04, 0x02]);
        let (code, name) = HidppPacket::parse(&err_pkt)
            .unwrap()
            .as_hidpp_error()
            .unwrap();
        assert_eq!(code, 0x02);
        assert_eq!(name, "InvalidArgument");

        // Truncated packet rejected
        assert!(HidppPacket::parse(&[0x11, 0xFF, 0x00]).is_err());
        assert!(HidppPacket::parse(&[0x99, 0xFF, 0x00, 0x00, 0, 0, 0]).is_err());
    }

    #[test]
    fn validates_unified_battery_boundaries_without_inferring_charging() {
        let valid = HidppPacket::parse(&HidppPacket::new_long(
            0xFF,
            0x04,
            0x01,
            0x01,
            &[85, 0x04, 0x00],
        ))
        .unwrap();
        let batt = parse_unified_battery_status(&valid).unwrap();
        assert_eq!(batt.percent, Some(85));
        assert_eq!(batt.charging_status, HidppChargingStatus::Discharging);

        let invalid_pct = HidppPacket::parse(&HidppPacket::new_long(
            0xFF,
            0x04,
            0x01,
            0x01,
            &[101, 0x00, 0x01],
        ))
        .unwrap();
        let batt2 = parse_unified_battery_status(&invalid_pct).unwrap();
        assert_eq!(batt2.percent, None);
        assert_eq!(batt2.charging_status, HidppChargingStatus::Charging);
    }

    #[test]
    fn encodes_and_decodes_k380s_fn_inversion_change_host_and_dpi() {
        let fn_reply = HidppPacket::parse(&HidppPacket::new_long(
            0xFF,
            0x09,
            0x00,
            0x02,
            &[0x00, 0x01, 0x00],
        ))
        .unwrap();
        assert_eq!(
            parse_fn_inversion_state(&fn_reply, FEAT_FN_INVERSION_MULTI_HOST),
            Some((0, true, false))
        );

        let host_reply =
            HidppPacket::parse(&HidppPacket::new_long(0xFF, 0x07, 0x00, 0x02, &[3, 1])).unwrap();
        assert_eq!(parse_change_host_info(&host_reply), Some((3, 1)));

        let dpi_list_pkt = HidppPacket::parse(&HidppPacket::new_long(
            0xFF,
            0x0A,
            0x01,
            0x04,
            &[0, 0x03, 0x20, 0x06, 0x40, 0x0C, 0x80, 0x00, 0x00],
        ))
        .unwrap();
        assert_eq!(parse_dpi_list(&dpi_list_pkt), vec![800, 1600, 3200]);

        let dpi_cur_pkt = HidppPacket::parse(&HidppPacket::new_long(
            0xFF,
            0x0A,
            0x02,
            0x05,
            &[0, 0x06, 0x40, 0x03, 0x20],
        ))
        .unwrap();
        assert_eq!(parse_sensor_dpi(&dpi_cur_pkt), Some((1600, 800)));
    }
    #[test]
    fn special_key_filter_rejects_unrelated_events_and_ordinary_reports() {
        for (address, index, func, sw, expected) in [
            (0, 5, 0, 0, Some(true)),
            (255, 5, 0, 0, Some(true)),
            (1, 5, 0, 0, None),
            (0, 4, 0, 0, None),
            (0, 5, 1, 0, None),
            (0, 5, 0, 1, None),
        ] {
            let packet = HidppPacket::parse(&HidppPacket::new_long(
                address,
                index,
                func,
                sw,
                &[0, 0, 0, 0xbf],
            ))
            .unwrap();
            assert_eq!(packet.shortcut_pressed(255, 5, 0xbf), expected);
        }
        let release = HidppPacket::parse(&HidppPacket::new_long(0, 5, 0, 0, &[])).unwrap();
        assert_eq!(release.shortcut_pressed(0, 5, 0xbf), Some(false));
        assert!(HidppPacket::parse(&[0x01, 0, 0, 0, 0, 0, 0, 0]).is_err());
        assert!(HidppPacket::parse(&[0x11; 19]).is_err());
    }
    #[test]
    fn transient_diversion_never_sets_persistent_flags() {
        for (enabled, flags) in [(true, 3), (false, 2)] {
            let req = build_reprog_set_cid_reporting(0xff, 9, 15, 0x10a, enabled, false, None);
            assert_eq!(&req[..9], &[0x11, 0xff, 9, 0x3f, 1, 10, flags, 0, 0]);
        }
    }
}
