//! Logitech HID++ 2.0 session client and dynamic feature engine.
//!
//! Operates strictly through `system_core::HidTransport` (no OS handles here)
//! and never assumes fixed dynamic feature indices or broadcasts to Bolt slots.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use system_core::{HidTransport, Result, SystemCoreError};
use system_protocol::hidpp20::{
    FEAT_ADJUSTABLE_DPI, FEAT_CHANGE_HOST, FEAT_DEVICE_NAME, FEAT_DISABLE_KEYS, FEAT_FEATURE_SET,
    FEAT_FN_INVERSION, FEAT_FN_INVERSION_MULTI_HOST, FEAT_FN_INVERSION_V2, FEAT_FW_INFO,
    FEAT_HOSTS_INFO, FEAT_MULTIPLATFORM, FEAT_REPROG_CONTROLS_V4, FEAT_UNIFIED_BATTERY,
    HIDPP_BOLT_SLOT_MAX, HIDPP_BOLT_SLOT_MIN, HIDPP_LONG_LEN, HidppControlInfo, HidppPacket,
    HidppUnifiedBattery, build_change_host_get_info, build_change_host_set,
    build_device_name_get_chunk, build_device_name_get_length, build_disable_keys_get_capabilities,
    build_disable_keys_get_state, build_disable_keys_set_state, build_dpi_get_sensor_count,
    build_dpi_get_sensor_dpi, build_dpi_get_sensor_dpi_list, build_dpi_set_sensor_dpi,
    build_feature_set_get_count, build_feature_set_get_id, build_fn_inversion_get,
    build_fn_inversion_set, build_fw_get_device_info, build_fw_get_entity_info,
    build_hosts_info_get_host_descriptor, build_multiplatform_get_feature_infos,
    build_multiplatform_get_platform, build_multiplatform_set_platform, build_reprog_get_cid_info,
    build_reprog_get_cid_reporting, build_reprog_get_count, build_reprog_set_cid_reporting,
    build_root_get_feature, build_root_ping, build_unified_battery_get_status,
    parse_change_host_info, parse_dpi_list, parse_feature_set_id, parse_fn_inversion_state,
    parse_fw_entity_info, parse_reprog_cid_info, parse_root_get_feature, parse_root_ping,
    parse_sensor_dpi, parse_unified_battery_status,
};

const HIDPP_RESPONSE_TIMEOUT: Duration = Duration::from_millis(1500);
const HIDPP_POLL_STEP: Duration = Duration::from_millis(120);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HidppFnLockState {
    pub feature_id: u16,
    pub host_index: u8,
    pub fn_inverted: bool,
    pub default_inverted: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HidppHostEntry {
    pub slot_index: u8,
    pub friendly_name: Option<String>,
    pub paired: Option<bool>,
    pub bus_type: Option<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HidppOsPlatformEntry {
    pub index: u8,
    pub label: String,
    pub os_mask: u16,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HidppControlEntry {
    pub info: HidppControlInfo,
    pub diverted: bool,
    pub persistent_remap: bool,
    pub remapped_cid: Option<u16>,
    #[serde(default)]
    pub original_cid: Option<u16>,
}
impl HidppControlEntry {
    pub fn safe_shortcut(&self) -> bool {
        self.info.divertable
            && self.info.flags & 0x89 == 0
            && self.info.flags & 6 != 0
            && matches!(self.info.control_id, 0xbf | 0x103 | 0x106 | 0x108 | 0x10a)
            && !self.diverted
            && !self.persistent_remap
            && self
                .remapped_cid
                .is_none_or(|cid| cid == self.info.control_id)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HidppDpiState {
    pub sensor_index: u8,
    pub current_dpi: u16,
    pub default_dpi: u16,
    pub supported_dpis: Vec<u16>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HidppBoltSlotSummary {
    pub slot_index: u8,
    pub protocol_version: String,
    pub device_name: Option<String>,
}

/// Complete, read-back-verified HID++ 2.0 snapshot for a selected Logitech device or Bolt slot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HidppDeviceState {
    pub device_index: u8,
    pub protocol_version: String,
    pub device_name: Option<String>,
    pub firmware_versions: Vec<String>,
    /// Map of 16-bit HID++ 2.0 Feature ID -> resolved dynamic runtime feature index.
    pub discovered_features: BTreeMap<u16, u8>,
    #[serde(default)]
    pub feature_versions: BTreeMap<u16, u8>,
    #[serde(default)]
    pub active_shortcut: Option<u16>,
    #[serde(default)]
    pub k380s: bool,
    #[serde(default)]
    pub original_fn: Option<bool>,
    #[serde(default)]
    pub original_mask: Option<u8>,
    #[serde(default)]
    pub original_os: Option<u8>,
    pub battery: Option<HidppUnifiedBattery>,
    pub fn_lock: Option<HidppFnLockState>,
    pub host_count: u8,
    pub current_host: Option<u8>,
    pub hosts: Vec<HidppHostEntry>,
    pub current_os_platform: Option<u8>,
    pub os_platforms: Vec<HidppOsPlatformEntry>,
    pub disableable_keys_mask: Option<u8>,
    pub disabled_keys_mask: Option<u8>,
    pub controls: Vec<HidppControlEntry>,
    pub dpi: Option<HidppDpiState>,
    pub bolt_slots: Vec<HidppBoltSlotSummary>,
    pub modified_settings: Vec<String>,
}

/// Stateful HID++ 2.0 protocol client operating over a single `HidTransport`.
pub struct HidppClient {
    sw_id: u8,
    deadline: Option<Instant>,
    k380s: bool,
}

impl Default for HidppClient {
    fn default() -> Self {
        Self::new()
    }
}

impl HidppClient {
    pub fn new() -> Self {
        Self {
            sw_id: 1,
            deadline: None,
            k380s: false,
        }
    }
    /// Use a nonzero starting ID across independently opened Windows handles.
    pub fn for_device(k380s: bool, seed: u8) -> Self {
        Self {
            sw_id: seed % 15 + 1,
            k380s,
            deadline: None,
        }
    }

    fn next_sw_id(&mut self) -> u8 {
        let cur = self.sw_id;
        self.sw_id = if self.sw_id >= 15 { 1 } else { self.sw_id + 1 };
        cur
    }

    /// Maps Windows `AccessDenied` ownership conflicts to an actionable user message.
    pub fn map_transport_error(err: SystemCoreError) -> SystemCoreError {
        match err {
            SystemCoreError::AccessDenied(detail) => SystemCoreError::AccessDenied(format!(
                "Logitech HID++ endpoint locked by another application (e.g. Logi Options+): {detail}"
            )),
            other => other,
        }
    }

    fn send(
        transport: &mut dyn HidTransport,
        packet: &[u8; HIDPP_LONG_LEN],
        cancel: &AtomicBool,
    ) -> Result<()> {
        if cancel.load(Ordering::Acquire) {
            return Err(SystemCoreError::Cancelled(
                "HID++ operation cancelled".into(),
            ));
        }
        // Windows WriteFile expects the collection's maximum output size, including ID.
        let n = usize::from(transport.interface_info().output_report_byte_length);
        if !(HIDPP_LONG_LEN..=512).contains(&n) {
            return Err(SystemCoreError::ProtocolError(
                "Invalid HID++ output buffer size".into(),
            ));
        }
        let mut output = [0u8; 512];
        output[..HIDPP_LONG_LEN].copy_from_slice(packet);
        if transport
            .write_output_report(&output[..n])
            .map_err(Self::map_transport_error)?
            != n
        {
            return Err(SystemCoreError::ProtocolError(
                "Incomplete HID++ output".into(),
            ));
        }
        Ok(())
    }
    fn transact(
        &mut self,
        transport: &mut dyn HidTransport,
        device_index: u8,
        packet: [u8; HIDPP_LONG_LEN],
        cancel: &AtomicBool,
    ) -> Result<HidppPacket> {
        if self.deadline.is_some_and(|end| Instant::now() >= end) {
            return Err(SystemCoreError::Timeout {
                timeout_ms: 18000,
                context: "HID++ analysis budget".into(),
            });
        }
        let sw_id = packet[3] & 15;
        let expected_feat = packet[2];
        Self::send(transport, &packet, cancel)?;

        let until = Instant::now() + HIDPP_RESPONSE_TIMEOUT;
        let deadline = self.deadline.map_or(until, |v| v.min(until));
        while Instant::now() < deadline {
            if cancel.load(Ordering::Relaxed) {
                return Err(SystemCoreError::Cancelled(
                    "HID++ transaction cancelled".to_string(),
                ));
            }
            match transport.read_input_timeout(
                HIDPP_POLL_STEP.min(deadline.saturating_duration_since(Instant::now())),
                cancel,
            ) {
                Ok(Some(bytes)) => {
                    let Ok(parsed) = HidppPacket::parse(&bytes) else {
                        continue;
                    };
                    let ble = transport.interface_info().usage_page == 0xff43;
                    if ble && parsed.report_id != 0x11 {
                        continue;
                    }
                    let direct_ble = ble
                        && matches!(device_index, 0 | 255)
                        && matches!(parsed.device_index, 0 | 255);
                    if parsed.device_index != device_index && !direct_ble {
                        continue;
                    }
                    if let Some((code, name)) = parsed.as_hidpp_error() {
                        if bytes[3] == expected_feat && parsed.params.first() == Some(&packet[3]) {
                            return Err(SystemCoreError::ProtocolError(format!(
                                "HID++ error 0x{code:02X} ({name}) on feature_idx=0x{expected_feat:02X}"
                            )));
                        }
                        continue;
                    }
                    if parsed.sw_id == sw_id
                        && parsed.feature_index == expected_feat
                        && parsed.function_id == packet[3] >> 4
                    {
                        return Ok(parsed);
                    }
                }
                Ok(None) => continue,
                Err(e) => return Err(Self::map_transport_error(e)),
            }
        }

        Err(SystemCoreError::Timeout {
            timeout_ms: HIDPP_RESPONSE_TIMEOUT.as_millis() as u64,
            context: format!(
                "Timed out waiting for HID++ response (dev=0x{device_index:02X}, feat_idx=0x{expected_feat:02X})"
            ),
        })
    }

    fn resolve_feature(
        &mut self,
        transport: &mut dyn HidTransport,
        device_index: u8,
        feature_id: u16,
        cancel: &AtomicBool,
    ) -> Result<Option<(u8, u8)>> {
        let sw = self.next_sw_id();
        let req = build_root_get_feature(device_index, sw, feature_id);
        let resp = self.transact(transport, device_index, req, cancel)?;
        Ok(parse_root_get_feature(&resp)
            .filter(|(idx, _, _)| *idx != 0xff)
            .map(|(idx, _, ver)| (idx, ver)))
    }
    /// Re-resolve the live feature before any configuration operation on a reopened handle.
    pub fn verify_feature(
        &mut self,
        hid: &mut dyn HidTransport,
        state: &HidppDeviceState,
        id: u16,
        cancel: &AtomicBool,
    ) -> Result<u8> {
        let (idx, version) = self
            .resolve_feature(hid, state.device_index, id, cancel)?
            .ok_or_else(|| {
                SystemCoreError::ProtocolError("Feature no longer available. Analyze again.".into())
            })?;
        if state.discovered_features.get(&id) != Some(&idx)
            || (version != 0 && state.feature_versions.get(&id) != Some(&version))
        {
            return Err(SystemCoreError::ProtocolError(
                "Feature table changed. Reconnect and Analyze.".into(),
            ));
        }
        Ok(idx)
    }
    /// Probes individual Logi Bolt receiver slots `1..=6` without broadcasting writes.
    pub fn enumerate_bolt_slots(
        &mut self,
        transport: &mut dyn HidTransport,
        cancel: &AtomicBool,
    ) -> Vec<HidppBoltSlotSummary> {
        let mut slots = Vec::new();
        for slot in HIDPP_BOLT_SLOT_MIN..=HIDPP_BOLT_SLOT_MAX {
            if cancel.load(Ordering::Relaxed) {
                break;
            }
            let sw = self.next_sw_id();
            let ping = build_root_ping(slot, sw, 0xA5);
            if let Ok(resp) = self.transact(transport, slot, ping, cancel)
                && let Some((maj, min, echo)) = parse_root_ping(&resp)
                && echo == 0xa5
                && maj >= 2
            {
                let name = self
                    .resolve_feature(transport, slot, FEAT_DEVICE_NAME, cancel)
                    .ok()
                    .flatten()
                    .and_then(|(idx, _)| self.read_device_name(transport, slot, idx, cancel).ok())
                    .flatten();
                slots.push(HidppBoltSlotSummary {
                    slot_index: slot,
                    protocol_version: format!("{maj}.{min}"),
                    device_name: name,
                });
            }
        }
        slots
    }

    /// Performs read-only dynamic feature discovery and standard state inspection
    /// on the exact selected `device_index` (`0xFF` direct/BLE or `1..=6` Bolt slot).
    pub fn inspect_device(
        &mut self,
        transport: &mut dyn HidTransport,
        device_index: u8,
        is_receiver: bool,
        cancel: &AtomicBool,
    ) -> Result<HidppDeviceState> {
        let bolt_slots = if is_receiver {
            self.enumerate_bolt_slots(transport, cancel)
        } else {
            Vec::new()
        };
        // For automatic receiver inspection use only a responding slot.
        let device_index = if is_receiver && device_index == 0 {
            bolt_slots
                .first()
                .ok_or_else(|| {
                    SystemCoreError::DeviceNotFound("No responsive HID++ 2.0 receiver slots".into())
                })?
                .slot_index
        } else {
            device_index
        };
        self.deadline = Some(Instant::now() + Duration::from_secs(18));
        let sw = self.next_sw_id();
        let ping_req = build_root_ping(device_index, sw, 0x5a);
        let (device_index, ping_resp) =
            match self.transact(transport, device_index, ping_req, cancel) {
                Err(SystemCoreError::Timeout { .. })
                    if !is_receiver
                        && device_index == 0xff
                        && transport.interface_info().usage_page == 0xff43 =>
                {
                    // One read-only fallback. Never retry a write at a second address.
                    let sw = self.next_sw_id();
                    (
                        0,
                        self.transact(transport, 0, build_root_ping(0, sw, 0x5a), cancel)?,
                    )
                }
                response => (device_index, response?),
            };
        let (maj, min, _) = parse_root_ping(&ping_resp)
            .filter(|(major, _, echo)| *major >= 2 && *echo == 0x5a)
            .ok_or_else(|| {
                SystemCoreError::ProtocolError("Invalid HID++ 2.0 ping echo or version".into())
            })?;
        let protocol_version = format!("{maj}.{min}");

        let mut discovered_features = BTreeMap::from([(0, 0)]);
        let mut feature_versions = BTreeMap::new();
        if let Ok(Some((fset_idx, ver))) =
            self.resolve_feature(transport, device_index, FEAT_FEATURE_SET, cancel)
        {
            discovered_features.insert(FEAT_FEATURE_SET, fset_idx);
            feature_versions.insert(FEAT_FEATURE_SET, ver);
            let sw_cnt = self.next_sw_id();
            if let Ok(cnt_resp) = self.transact(
                transport,
                device_index,
                build_feature_set_get_count(device_index, fset_idx, sw_cnt),
                cancel,
            ) && let Some(&count) = cnt_resp.params.first()
            {
                for entry_idx in 1..=count.min(64) {
                    let sw_id_req = self.next_sw_id();
                    if let Ok(id_resp) = self.transact(
                        transport,
                        device_index,
                        build_feature_set_get_id(device_index, fset_idx, sw_id_req, entry_idx),
                        cancel,
                    ) && let Some((feat_id, _, version)) = parse_feature_set_id(&id_resp)
                        && feat_id != 0
                    {
                        if discovered_features
                            .get(&feat_id)
                            .is_some_and(|v| *v != entry_idx)
                            || discovered_features
                                .iter()
                                .any(|(id, v)| *id != feat_id && *v == entry_idx)
                        {
                            return Err(SystemCoreError::ProtocolError(
                                "Conflicting HID++ feature table".into(),
                            ));
                        }
                        discovered_features.insert(feat_id, entry_idx);
                        feature_versions.insert(feat_id, version);
                    }
                }
            }
        }

        // Also resolve key features directly via Root in case FeatureSet omitted or truncated.
        for candidate in [
            FEAT_FW_INFO,
            FEAT_DEVICE_NAME,
            FEAT_UNIFIED_BATTERY,
            FEAT_CHANGE_HOST,
            FEAT_HOSTS_INFO,
            FEAT_REPROG_CONTROLS_V4,
            FEAT_ADJUSTABLE_DPI,
            FEAT_FN_INVERSION_MULTI_HOST,
            FEAT_FN_INVERSION_V2,
            FEAT_FN_INVERSION,
            FEAT_DISABLE_KEYS,
            FEAT_MULTIPLATFORM,
        ] {
            if !discovered_features.contains_key(&candidate)
                && let Ok(Some((idx, ver))) =
                    self.resolve_feature(transport, device_index, candidate, cancel)
            {
                if discovered_features.values().any(|v| *v == idx) {
                    return Err(SystemCoreError::ProtocolError(
                        "Duplicate HID++ feature index".into(),
                    ));
                }
                discovered_features.insert(candidate, idx);
                feature_versions.insert(candidate, ver);
            }
        }
        if discovered_features.len() <= 1 {
            return Err(SystemCoreError::ProtocolError(
                "HID++ feature discovery returned no usable indices".into(),
            ));
        }
        // Only use documented layouts of versioned features.
        if feature_versions
            .get(&FEAT_HOSTS_INFO)
            .is_some_and(|v| *v < 2)
        {
            discovered_features.remove(&FEAT_HOSTS_INFO);
        }
        if feature_versions.get(&FEAT_MULTIPLATFORM) == Some(&0) {
            discovered_features.remove(&FEAT_MULTIPLATFORM);
        }
        let device_name = discovered_features
            .get(&FEAT_DEVICE_NAME)
            .copied()
            .and_then(|idx| {
                self.read_device_name(transport, device_index, idx, cancel)
                    .ok()
            })
            .flatten();

        let firmware_versions = if let Some(&idx) = discovered_features.get(&FEAT_FW_INFO) {
            self.read_firmware_versions(
                transport,
                device_index,
                idx,
                feature_versions[&FEAT_FW_INFO],
                cancel,
            )?
        } else {
            Vec::new()
        };

        let battery = discovered_features
            .get(&FEAT_UNIFIED_BATTERY)
            .copied()
            .and_then(|idx| {
                let caps_sw = self.next_sw_id();
                let caps = self
                    .transact(
                        transport,
                        device_index,
                        HidppPacket::new_long(device_index, idx, 0, caps_sw, &[]),
                        cancel,
                    )
                    .ok()?;
                let sw = self.next_sw_id();
                self.transact(
                    transport,
                    device_index,
                    build_unified_battery_get_status(device_index, idx, sw),
                    cancel,
                )
                .ok()
                .and_then(|p| parse_unified_battery_status(&p))
                .and_then(|mut batt| {
                    if caps.params[1] & 2 == 0 {
                        batt.percent = None;
                    }
                    if batt.level_flags & !caps.params[0] != 0 || batt.level_flags.count_ones() > 1
                    {
                        batt.level_flags = 0
                    }
                    (batt.percent.is_some() || batt.level_flags != 0).then_some(batt)
                })
            });

        let (host_count, current_host) = discovered_features
            .get(&FEAT_CHANGE_HOST)
            .copied()
            .and_then(|idx| {
                let sw = self.next_sw_id();
                self.transact(
                    transport,
                    device_index,
                    build_change_host_get_info(device_index, idx, sw),
                    cancel,
                )
                .ok()
                .and_then(|p| parse_change_host_info(&p))
            })
            .map(|(cnt, cur)| (cnt, Some(cur)))
            .unwrap_or((0, None));
        // HostsInfo can expose the active slot even on keyboards without ChangeHost.
        let info_host = discovered_features.get(&FEAT_HOSTS_INFO).and_then(|idx| {
            let sw = self.next_sw_id();
            let resp = self
                .transact(
                    transport,
                    device_index,
                    HidppPacket::new_long(device_index, *idx, 0, sw, &[]),
                    cancel,
                )
                .ok()?;
            let count = *resp.params.get(2)?;
            let current = *resp.params.get(3)?;
            (count <= 6 && current < count).then_some((count, current))
        });
        let (host_count, current_host) = match (current_host, info_host) {
            (Some(cur), Some(pair)) if pair != (host_count, cur) => {
                return Err(SystemCoreError::ProtocolError(
                    "Conflicting active HID++ host slots".into(),
                ));
            }
            (None, Some((count, cur))) => {
                discovered_features.remove(&FEAT_CHANGE_HOST);
                (count, Some(cur))
            }
            _ => (host_count, current_host),
        };
        let hosts = if host_count > 0 {
            self.read_hosts(
                transport,
                device_index,
                host_count,
                discovered_features.get(&FEAT_HOSTS_INFO).copied(),
                cancel,
            )
        } else {
            Vec::new()
        };

        let fn_lock = self.read_fn_lock(
            transport,
            device_index,
            &discovered_features,
            current_host.unwrap_or(0xff),
            cancel,
        );

        let (current_os_platform, os_platforms) = discovered_features
            .get(&FEAT_MULTIPLATFORM)
            .copied()
            .map(|idx| {
                self.read_multiplatform(
                    transport,
                    device_index,
                    idx,
                    current_host.unwrap_or(0),
                    cancel,
                )
            })
            .unwrap_or((None, Vec::new()));

        let (disableable_keys_mask, disabled_keys_mask) = discovered_features
            .get(&FEAT_DISABLE_KEYS)
            .copied()
            .map(|idx| self.read_disable_keys(transport, device_index, idx, cancel))
            .unwrap_or((None, None));

        let controls = discovered_features
            .get(&FEAT_REPROG_CONTROLS_V4)
            .copied()
            .map(|idx| self.read_reprog_controls(transport, device_index, idx, cancel))
            .unwrap_or_default();

        let dpi = discovered_features
            .get(&FEAT_ADJUSTABLE_DPI)
            .copied()
            .and_then(|idx| self.read_dpi(transport, device_index, idx, cancel));
        if self.deadline.take().is_some_and(|v| Instant::now() >= v) {
            return Err(SystemCoreError::Timeout {
                timeout_ms: 18000,
                context: "HID++ analysis budget".into(),
            });
        }
        if cancel.load(Ordering::Acquire) {
            return Err(SystemCoreError::Cancelled(
                "HID++ inspection cancelled".into(),
            ));
        }
        if self.k380s
            && fn_lock.is_none()
            && current_host.is_none()
            && controls.is_empty()
            && current_os_platform.is_none()
            && disabled_keys_mask.is_none()
            && battery.is_none()
            && firmware_versions.is_empty()
        {
            return Err(SystemCoreError::ProtocolError(
                "No K380s feature state could be read".into(),
            ));
        }
        Ok(HidppDeviceState {
            device_index,
            protocol_version,
            device_name,
            firmware_versions,
            discovered_features,
            feature_versions,
            active_shortcut: None,
            k380s: self.k380s,
            battery,
            original_fn: fn_lock.as_ref().map(|f| f.fn_inverted),
            original_mask: disabled_keys_mask,
            original_os: current_os_platform,
            fn_lock,
            host_count,
            current_host,
            hosts,
            current_os_platform,
            os_platforms,
            disableable_keys_mask,
            disabled_keys_mask,
            controls,
            dpi,
            bolt_slots,
            modified_settings: Vec::new(),
        })
    }

    pub fn set_fn_lock(
        &mut self,
        transport: &mut dyn HidTransport,
        state: &HidppDeviceState,
        host_index: u8,
        fn_inverted: bool,
        cancel: &AtomicBool,
    ) -> Result<HidppFnLockState> {
        let (feat_id, feat_idx) = Self::pick_fn_feature(&state.discovered_features)?;
        if !state
            .fn_lock
            .as_ref()
            .is_some_and(|f| f.feature_id == feat_id && f.host_index == host_index)
        {
            return Err(SystemCoreError::InvalidArgument(
                "Fn setting unavailable for this host".into(),
            ));
        }
        if state.k380s {
            self.verify_feature(transport, state, feat_id, cancel)?;
            if self.read_fn_lock(
                transport,
                state.device_index,
                &state.discovered_features,
                host_index,
                cancel,
            ) != state.fn_lock
            {
                return Err(SystemCoreError::ProtocolError(
                    "Fn state changed. Refresh before applying.".into(),
                ));
            }
        }
        let sw = self.next_sw_id();
        let req = build_fn_inversion_set(
            state.device_index,
            feat_idx,
            sw,
            feat_id,
            host_index,
            fn_inverted,
        );
        let _ = self.transact(transport, state.device_index, req, cancel)?;
        self.read_fn_lock(
            transport,
            state.device_index,
            &state.discovered_features,
            host_index,
            cancel,
        )
        .filter(|f| f.fn_inverted == fn_inverted && f.host_index == host_index)
        .ok_or_else(|| {
            SystemCoreError::ProtocolError("Failed to read back Fn Lock state after write".into())
        })
    }

    pub fn switch_host(
        &mut self,
        transport: &mut dyn HidTransport,
        state: &HidppDeviceState,
        target_host: u8,
        cancel: &AtomicBool,
    ) -> Result<()> {
        let feat_idx = state
            .discovered_features
            .get(&FEAT_CHANGE_HOST)
            .copied()
            .ok_or_else(|| SystemCoreError::UnsupportedCapability {
                capability: "host_switching".to_string(),
                reason: "Device does not expose HID++ 0x1814 ChangeHost".to_string(),
            })?;
        if !(1..=6).contains(&state.host_count)
            || target_host >= state.host_count
            || state.current_host.is_none()
            || state.current_host == Some(target_host)
            || !state
                .hosts
                .iter()
                .any(|h| h.slot_index == target_host && h.paired != Some(false))
        {
            return Err(SystemCoreError::InvalidArgument(format!(
                "Host index {target_host} is unavailable or active ({} slots)",
                state.host_count
            )));
        }
        if state.k380s {
            self.verify_feature(transport, state, FEAT_CHANGE_HOST, cancel)?;
            let sw = self.next_sw_id();
            let info = self.transact(
                transport,
                state.device_index,
                build_change_host_get_info(state.device_index, feat_idx, sw),
                cancel,
            )?;
            if parse_change_host_info(&info).map(|(n, i)| (n, Some(i)))
                != Some((state.host_count, state.current_host))
            {
                return Err(SystemCoreError::ProtocolError(
                    "Host changed. Refresh before switching.".into(),
                ));
            }
        }
        let sw = self.next_sw_id();
        let req = build_change_host_set(state.device_index, feat_idx, sw, target_host);
        // ChangeHost disconnects before a reply. Do not synthesize read-back.
        Self::send(transport, &req, cancel)
    }

    pub fn set_os_layout(
        &mut self,
        transport: &mut dyn HidTransport,
        state: &HidppDeviceState,
        host_index: u8,
        os_platform_index: u8,
        cancel: &AtomicBool,
    ) -> Result<Option<u8>> {
        let feat_idx = state
            .discovered_features
            .get(&FEAT_MULTIPLATFORM)
            .copied()
            .ok_or_else(|| SystemCoreError::UnsupportedCapability {
                capability: "os_layout_mode".to_string(),
                reason: "Device does not expose HID++ 0x4531 MultiPlatform".to_string(),
            })?;
        if host_index != 0xff
            || !state
                .os_platforms
                .iter()
                .any(|p| p.index == os_platform_index)
        {
            return Err(SystemCoreError::InvalidArgument(
                "Unknown platform or inactive host".into(),
            ));
        }
        if state.k380s {
            self.verify_feature(transport, state, FEAT_MULTIPLATFORM, cancel)?;
            let live = self.read_multiplatform(
                transport,
                state.device_index,
                feat_idx,
                host_index,
                cancel,
            );
            if live.0 != state.current_os_platform || live.1 != state.os_platforms {
                return Err(SystemCoreError::ProtocolError(
                    "OS settings changed. Refresh before applying.".into(),
                ));
            }
        }
        let sw = self.next_sw_id();
        let req = build_multiplatform_set_platform(
            state.device_index,
            feat_idx,
            sw,
            host_index,
            os_platform_index,
        );
        let _ = self.transact(transport, state.device_index, req, cancel)?;
        let (read_back, _) =
            self.read_multiplatform(transport, state.device_index, feat_idx, host_index, cancel);
        read_back
            .filter(|v| *v == os_platform_index)
            .map(Some)
            .ok_or_else(|| SystemCoreError::ProtocolError("OS layout read-back mismatch".into()))
    }

    pub fn set_disabled_keys(
        &mut self,
        transport: &mut dyn HidTransport,
        state: &HidppDeviceState,
        disabled_mask: u8,
        cancel: &AtomicBool,
    ) -> Result<u8> {
        let feat_idx = state
            .discovered_features
            .get(&FEAT_DISABLE_KEYS)
            .copied()
            .ok_or_else(|| SystemCoreError::UnsupportedCapability {
                capability: "key_disable_control".to_string(),
                reason: "Device does not expose HID++ 0x4521 DisableKeys".to_string(),
            })?;
        let allowed = state.disableable_keys_mask.ok_or_else(|| {
            SystemCoreError::ProtocolError("Key mask capabilities not read".into())
        })?;
        if state.disabled_keys_mask.is_none() || allowed == 0 || disabled_mask & !allowed != 0 {
            return Err(SystemCoreError::InvalidArgument(
                "Unsupported disable-key mask".into(),
            ));
        }
        if state.k380s {
            self.verify_feature(transport, state, FEAT_DISABLE_KEYS, cancel)?;
            if self.read_disable_keys(transport, state.device_index, feat_idx, cancel)
                != (state.disableable_keys_mask, state.disabled_keys_mask)
            {
                return Err(SystemCoreError::ProtocolError(
                    "Key state changed. Refresh before applying.".into(),
                ));
            }
        }
        let bounded_mask = disabled_mask;
        let sw = self.next_sw_id();
        let req = build_disable_keys_set_state(state.device_index, feat_idx, sw, bounded_mask);
        let _ = self.transact(transport, state.device_index, req, cancel)?;
        let (_, read_back) =
            self.read_disable_keys(transport, state.device_index, feat_idx, cancel);
        read_back
            .filter(|v| *v == disabled_mask)
            .ok_or_else(|| SystemCoreError::ProtocolError("Key mask read-back mismatch".into()))
    }
    fn reporting(
        &mut self,
        hid: &mut dyn HidTransport,
        addr: u8,
        idx: u8,
        cid: u16,
        cancel: &AtomicBool,
    ) -> Result<(u8, u16, u8)> {
        let sw = self.next_sw_id();
        let p = self.transact(
            hid,
            addr,
            build_reprog_get_cid_reporting(addr, idx, sw, cid),
            cancel,
        )?;
        if p.params.len() < 6 || p.params[..2] != cid.to_be_bytes() {
            return Err(SystemCoreError::ProtocolError(
                "Unexpected shortcut reporting response".into(),
            ));
        }
        Ok((
            p.params[2],
            u16::from_be_bytes([p.params[3], p.params[4]]),
            p.params[5],
        ))
    }

    /// A single temporary, non-text shortcut. The owning thread keeps this handle
    /// from the final state check through cleanup. No persistent diversion bits.
    #[allow(clippy::too_many_arguments)]
    pub fn run_shortcut(
        &mut self,
        hid: &mut dyn HidTransport,
        state: &HidppDeviceState,
        cid: u16,
        stop: &AtomicBool,
        ready: std::sync::mpsc::Sender<()>,
        action: &(dyn Fn() -> bool + Send + Sync),
    ) -> Result<()> {
        if !state.k380s
            || !state
                .controls
                .iter()
                .any(|c| c.info.control_id == cid && c.safe_shortcut())
        {
            return Err(SystemCoreError::InvalidArgument(
                "Unverified special key".into(),
            ));
        }
        let addr = state.device_index;
        let idx = self.verify_feature(hid, state, FEAT_REPROG_CONTROLS_V4, stop)?;
        let before = self.reporting(hid, addr, idx, cid, stop)?;
        if before.0 != 0 || before.2 != 0 || !(before.1 == 0 || before.1 == cid) {
            return Err(SystemCoreError::ProtocolError(
                "This key is already in use. Refresh first.".into(),
            ));
        }
        if stop.load(Ordering::Acquire) {
            return Err(SystemCoreError::Cancelled(
                "Shortcut start cancelled".into(),
            ));
        }
        let expected = (1, before.1, before.2);
        let sw = self.next_sw_id();
        let enable = build_reprog_set_cid_reporting(addr, idx, sw, cid, true, false, None);
        let running = (|| {
            self.transact(hid, addr, enable, stop)?;
            if self.reporting(hid, addr, idx, cid, stop)? != expected {
                return Err(SystemCoreError::ProtocolError(
                    "Temporary shortcut read-back failed".into(),
                ));
            }
            ready
                .send(())
                .map_err(|_| SystemCoreError::Cancelled("Shortcut startup cancelled".into()))?;
            let mut held = false;
            let mut last = std::time::SystemTime::now();
            while !stop.load(Ordering::Acquire) {
                let result = hid.read_input_timeout(HIDPP_POLL_STEP, stop);
                if stop.load(Ordering::Acquire) {
                    break;
                }
                if last
                    .elapsed()
                    .map_or(true, |gap| gap > Duration::from_secs(3))
                {
                    break;
                }
                last = std::time::SystemTime::now();
                if let Some(bytes) = result?
                    && let Ok(packet) = HidppPacket::parse(&bytes)
                    && let Some(pressed) = packet.shortcut_pressed(addr, idx, cid)
                {
                    if pressed
                        && !held
                        && !std::panic::catch_unwind(std::panic::AssertUnwindSafe(action))
                            .unwrap_or(false)
                    {
                        return Err(SystemCoreError::Cancelled(
                            "Shortcut handler unavailable".into(),
                        ));
                    }
                    // A release clears the latch. No synthetic keys are held or injected.
                    held = pressed;
                }
            }
            Ok(())
        })();
        // Re-read even on an uncertain acknowledgement. Never change a different
        // owner's reporting or remap. No replay if this connection has gone away.
        let cleanup = AtomicBool::new(false);
        self.verify_feature(hid, state, FEAT_REPROG_CONTROLS_V4, &cleanup)?;
        let live = self.reporting(hid, addr, idx, cid, &cleanup)?;
        if live == expected {
            let sw = self.next_sw_id();
            self.transact(
                hid,
                addr,
                build_reprog_set_cid_reporting(addr, idx, sw, cid, false, false, None),
                &cleanup,
            )?;
            if self.reporting(hid, addr, idx, cid, &cleanup)? != before {
                return Err(SystemCoreError::ProtocolError(
                    "Shortcut restoration was not verified".into(),
                ));
            }
        } else if live != before {
            return Err(SystemCoreError::ProtocolError(
                "Shortcut ownership changed. Refresh the keyboard.".into(),
            ));
        }
        running
    }
    pub fn set_shortcut_diversion(
        &mut self,
        transport: &mut dyn HidTransport,
        state: &HidppDeviceState,
        control_id: u16,
        divert: bool,
        remap_cid: Option<u16>,
        cancel: &AtomicBool,
    ) -> Result<Option<u16>> {
        let feat_idx = state
            .discovered_features
            .get(&FEAT_REPROG_CONTROLS_V4)
            .copied()
            .ok_or_else(|| SystemCoreError::UnsupportedCapability {
                capability: "shortcut_customization".to_string(),
                reason: "Device does not expose HID++ 0x1B04 ReprogControlsV4".to_string(),
            })?;
        let source = state
            .controls
            .iter()
            .find(|c| {
                c.info.control_id == control_id
                    && c.info.remappable
                    && !c.diverted
                    && !c.persistent_remap
            })
            .ok_or_else(|| SystemCoreError::InvalidArgument("Unavailable shortcut".into()))?;
        let dest = remap_cid.unwrap_or(control_id);
        if divert
            || dest == 0
            || (dest != control_id
                && !state.controls.iter().any(|c| {
                    c.info.control_id == dest
                        && (1..=8).contains(&c.info.group)
                        && (source.info.group_mask & (1 << (c.info.group - 1))) != 0
                }))
        {
            return Err(SystemCoreError::InvalidArgument(
                "Unsupported shortcut group or diversion".into(),
            ));
        }
        if state.k380s {
            self.verify_feature(transport, state, FEAT_REPROG_CONTROLS_V4, cancel)?;
            let flags =
                self.reporting(transport, state.device_index, feat_idx, control_id, cancel)?;
            if flags != (0, source.remapped_cid.unwrap_or(0), 0) {
                return Err(SystemCoreError::ProtocolError(
                    "Shortcut changed. Refresh first.".into(),
                ));
            }
        }
        let sw = self.next_sw_id();
        let req = build_reprog_set_cid_reporting(
            state.device_index,
            feat_idx,
            sw,
            control_id,
            divert,
            false,
            Some(dest),
        );
        let _ = self.transact(transport, state.device_index, req, cancel)?;
        let sw = self.next_sw_id();
        let rsp = self.transact(
            transport,
            state.device_index,
            build_reprog_get_cid_reporting(state.device_index, feat_idx, sw, control_id),
            cancel,
        )?;
        if rsp.params.len() < 5
            || rsp.params[..2] != control_id.to_be_bytes()
            || rsp.params[2] & 5 != 0
        {
            return Err(SystemCoreError::ProtocolError(
                "Shortcut reporting mismatch".into(),
            ));
        }
        let mapped = u16::from_be_bytes([rsp.params[3], rsp.params[4]]);
        if mapped != dest && !(mapped == 0 && dest == control_id) {
            return Err(SystemCoreError::ProtocolError(
                "Shortcut mapping read-back mismatch".into(),
            ));
        }
        Ok((mapped != 0).then_some(mapped))
    }

    pub fn set_mouse_dpi(
        &mut self,
        transport: &mut dyn HidTransport,
        state: &HidppDeviceState,
        sensor_index: u8,
        dpi: u16,
        cancel: &AtomicBool,
    ) -> Result<u16> {
        let feat_idx = state
            .discovered_features
            .get(&FEAT_ADJUSTABLE_DPI)
            .copied()
            .ok_or_else(|| SystemCoreError::UnsupportedCapability {
                capability: "mouse_dpi_control".to_string(),
                reason: "Device does not expose HID++ 0x2201 AdjustableDpi".to_string(),
            })?;
        let dpi_info = state
            .dpi
            .as_ref()
            .ok_or_else(|| SystemCoreError::ProtocolError("DPI settings not read".into()))?;
        if dpi_info.sensor_index != sensor_index
            || dpi == 0
            || !dpi_info.supported_dpis.contains(&dpi)
        {
            return Err(SystemCoreError::InvalidArgument(
                "Unsupported DPI or sensor".into(),
            ));
        }
        let sw = self.next_sw_id();
        let req = build_dpi_set_sensor_dpi(state.device_index, feat_idx, sw, sensor_index, dpi);
        let _ = self.transact(transport, state.device_index, req, cancel)?;
        let read_back = self
            .read_dpi(transport, state.device_index, feat_idx, cancel)
            .map(|d| d.current_dpi)
            .filter(|v| *v == dpi)
            .ok_or_else(|| SystemCoreError::ProtocolError("DPI read-back mismatch".into()))?;
        Ok(read_back)
    }

    fn pick_fn_feature(features: &BTreeMap<u16, u8>) -> Result<(u16, u8)> {
        for fid in [
            FEAT_FN_INVERSION_MULTI_HOST,
            FEAT_FN_INVERSION_V2,
            FEAT_FN_INVERSION,
        ] {
            if let Some(&idx) = features.get(&fid) {
                return Ok((fid, idx));
            }
        }
        Err(SystemCoreError::UnsupportedCapability {
            capability: "fn_lock_control".to_string(),
            reason: "Device does not expose HID++ Fn Inversion (0x40A0/0x40A2/0x40A3)".to_string(),
        })
    }

    fn read_device_name(
        &mut self,
        transport: &mut dyn HidTransport,
        device_index: u8,
        name_idx: u8,
        cancel: &AtomicBool,
    ) -> Result<Option<String>> {
        let sw = self.next_sw_id();
        let len_resp = self.transact(
            transport,
            device_index,
            build_device_name_get_length(device_index, name_idx, sw),
            cancel,
        )?;
        let total = len_resp.params.first().copied().unwrap_or(0) as usize;
        if total == 0 || total > 96 {
            return Ok(None);
        }
        let mut raw_name = Vec::with_capacity(total);
        while raw_name.len() < total {
            let sw_c = self.next_sw_id();
            let chunk = self.transact(
                transport,
                device_index,
                build_device_name_get_chunk(device_index, name_idx, sw_c, raw_name.len() as u8),
                cancel,
            )?;
            let take = (total - raw_name.len()).min(chunk.params.len());
            if take == 0 {
                break;
            }
            raw_name.extend_from_slice(&chunk.params[..take]);
        }
        let s = String::from_utf8_lossy(&raw_name)
            .trim_matches('\0')
            .trim()
            .chars()
            .filter(|c| !c.is_control())
            .collect::<String>();
        Ok(if s.is_empty() { None } else { Some(s) })
    }

    fn read_firmware_versions(
        &mut self,
        transport: &mut dyn HidTransport,
        device_index: u8,
        fw_idx: u8,
        version: u8,
        cancel: &AtomicBool,
    ) -> Result<Vec<String>> {
        let sw = self.next_sw_id();
        let Ok(info_resp) = self.transact(
            transport,
            device_index,
            build_fw_get_device_info(device_index, fw_idx, sw),
            cancel,
        ) else {
            return Ok(Vec::new());
        };
        if self.k380s
            && version >= 1
            && info_resp.params.get(7..13).is_some_and(|model| {
                model.iter().any(|b| *b != 0) && model != [0xb3, 0x77, 0, 0, 0, 0]
            })
        {
            return Err(SystemCoreError::ProtocolError(
                "K380s model mismatch".into(),
            ));
        }
        let count = info_resp.params.first().copied().unwrap_or(0).min(8);
        let mut versions = Vec::new();
        for entity_idx in 0..count {
            let sw_e = self.next_sw_id();
            if let Ok(resp) = self.transact(
                transport,
                device_index,
                build_fw_get_entity_info(device_index, fw_idx, sw_e, entity_idx),
                cancel,
            ) && let Some(v) = parse_fw_entity_info(&resp)
            {
                versions.push(v);
            }
        }
        Ok(versions)
    }

    fn read_hosts(
        &mut self,
        transport: &mut dyn HidTransport,
        device_index: u8,
        host_count: u8,
        hosts_info_idx: Option<u8>,
        cancel: &AtomicBool,
    ) -> Vec<HidppHostEntry> {
        let mut entries = Vec::new();
        for slot in 0..host_count.min(6) {
            let friendly_name = None;
            let mut paired = None;
            let mut bus_type = None;
            if let Some(info_idx) = hosts_info_idx {
                let sw_d = self.next_sw_id();
                if let Ok(desc) = self.transact(
                    transport,
                    device_index,
                    build_hosts_info_get_host_descriptor(device_index, info_idx, sw_d, slot),
                    cancel,
                ) && desc.params.len() >= 5
                    && desc.params[0] == slot
                {
                    paired = match desc.params[1] {
                        0 => Some(false),
                        1 => Some(true),
                        _ => None,
                    };
                    bus_type = Some(desc.params[2]);
                }
            }
            entries.push(HidppHostEntry {
                slot_index: slot,
                friendly_name,
                paired,
                bus_type,
            });
        }
        entries
    }

    fn read_fn_lock(
        &mut self,
        transport: &mut dyn HidTransport,
        device_index: u8,
        features: &BTreeMap<u16, u8>,
        host_index: u8,
        cancel: &AtomicBool,
    ) -> Option<HidppFnLockState> {
        let (feat_id, feat_idx) = Self::pick_fn_feature(features).ok()?;
        let sw = self.next_sw_id();
        let resp = self
            .transact(
                transport,
                device_index,
                build_fn_inversion_get(device_index, feat_idx, sw, feat_id, host_index),
                cancel,
            )
            .ok()?;
        let (hi, fn_inverted, default_inverted) = parse_fn_inversion_state(&resp, feat_id)?;
        if feat_id == FEAT_FN_INVERSION_MULTI_HOST && host_index != 0xff && hi != host_index {
            return None;
        }
        Some(HidppFnLockState {
            feature_id: feat_id,
            host_index: hi,
            fn_inverted,
            default_inverted,
        })
    }

    fn read_multiplatform(
        &mut self,
        transport: &mut dyn HidTransport,
        device_index: u8,
        mp_idx: u8,
        _host_index: u8,
        cancel: &AtomicBool,
    ) -> (Option<u8>, Vec<HidppOsPlatformEntry>) {
        let mut platforms = Vec::new();
        let sw_i = self.next_sw_id();
        if let Ok(info) = self.transact(
            transport,
            device_index,
            build_multiplatform_get_feature_infos(device_index, mp_idx, sw_i),
            cancel,
        ) && info.params.len() >= 7
        {
            let current = (info.params[6] != 255).then_some(info.params[6]);
            if info.params[0] & 2 != 0 && info.params[2] != 0 {
                for i in 0..info.params[3].min(32) {
                    let sw = self.next_sw_id();
                    if let Ok(desc) = self.transact(
                        transport,
                        device_index,
                        build_multiplatform_get_platform(device_index, mp_idx, sw, i),
                        cancel,
                    ) && desc.params.len() >= 8
                        && desc.params[1] == i
                        && desc.params[0] != 255
                    {
                        let index = desc.params[0];
                        let os_mask = u16::from_be_bytes([desc.params[2], desc.params[3]]);
                        let names = [
                            (0x100, "Windows"),
                            (0x200, "Windows Embedded"),
                            (0x400, "Linux"),
                            (0x800, "ChromeOS"),
                            (0x1000, "Android"),
                            (0x2000, "macOS"),
                            (0x4000, "iOS"),
                            (0x8000, "webOS"),
                            (1, "Tizen"),
                        ];
                        let label = names
                            .into_iter()
                            .filter_map(|(bit, name)| (os_mask & bit != 0).then_some(name))
                            .collect::<Vec<_>>()
                            .join(" / ");
                        if !label.is_empty()
                            && !platforms
                                .iter()
                                .any(|p: &HidppOsPlatformEntry| p.index == index)
                        {
                            platforms.push(HidppOsPlatformEntry {
                                index,
                                label,
                                os_mask,
                            });
                        }
                    }
                }
            }
            return (current, platforms);
        }
        (None, platforms)
    }

    fn read_disable_keys(
        &mut self,
        transport: &mut dyn HidTransport,
        device_index: u8,
        dk_idx: u8,
        cancel: &AtomicBool,
    ) -> (Option<u8>, Option<u8>) {
        let sw_c = self.next_sw_id();
        let disableable = self
            .transact(
                transport,
                device_index,
                build_disable_keys_get_capabilities(device_index, dk_idx, sw_c),
                cancel,
            )
            .ok()
            .and_then(|p| p.params.first().copied());
        let sw_s = self.next_sw_id();
        let disabled = self
            .transact(
                transport,
                device_index,
                build_disable_keys_get_state(device_index, dk_idx, sw_s),
                cancel,
            )
            .ok()
            .and_then(|p| p.params.first().copied());
        (disableable, disabled)
    }

    fn read_reprog_controls(
        &mut self,
        transport: &mut dyn HidTransport,
        device_index: u8,
        rc_idx: u8,
        cancel: &AtomicBool,
    ) -> Vec<HidppControlEntry> {
        let sw_c = self.next_sw_id();
        let Ok(cnt_resp) = self.transact(
            transport,
            device_index,
            build_reprog_get_count(device_index, rc_idx, sw_c),
            cancel,
        ) else {
            return Vec::new();
        };
        let count = cnt_resp.params.first().copied().unwrap_or(0).min(64);
        let mut out = Vec::new();
        for idx in 0..count {
            let sw_i = self.next_sw_id();
            if let Ok(info_resp) = self.transact(
                transport,
                device_index,
                build_reprog_get_cid_info(device_index, rc_idx, sw_i, idx),
                cancel,
            ) && let Some(mut info) = parse_reprog_cid_info(&info_resp)
                && info.control_id != 0
                && (info.divertable || info.remappable || info.group != 0)
            {
                // Do not offer ordinary keys, mouse buttons, virtual controls or Fn toggles as K380s remap sources.
                if self.k380s && (info.flags & 6 == 0 || info.flags & 0x89 != 0) {
                    info.remappable = false;
                }
                let sw_r = self.next_sw_id();
                if let Ok(rep) = self.transact(
                    transport,
                    device_index,
                    build_reprog_get_cid_reporting(device_index, rc_idx, sw_r, info.control_id),
                    cancel,
                ) && rep.params.len() >= 5
                    && rep.params[..2] == info.control_id.to_be_bytes()
                {
                    if self.k380s && (rep.params[2] & !5 != 0 || rep.params.get(5) != Some(&0)) {
                        continue;
                    }
                    let diverted = (rep.params[2] & 1) != 0;
                    let persistent_remap = (rep.params[2] & 4) != 0;
                    let mut remapped_cid = None;
                    let r = u16::from_be_bytes([rep.params[3], rep.params[4]]);
                    if r != 0 {
                        remapped_cid = Some(r);
                    }
                    out.push(HidppControlEntry {
                        info,
                        diverted,
                        persistent_remap,
                        remapped_cid,
                        original_cid: remapped_cid,
                    });
                }
            }
        }
        out
    }

    fn read_dpi(
        &mut self,
        transport: &mut dyn HidTransport,
        device_index: u8,
        dpi_idx: u8,
        cancel: &AtomicBool,
    ) -> Option<HidppDpiState> {
        let sw_c = self.next_sw_id();
        let cnt = self
            .transact(
                transport,
                device_index,
                build_dpi_get_sensor_count(device_index, dpi_idx, sw_c),
                cancel,
            )
            .ok()
            .and_then(|p| p.params.first().copied())
            .unwrap_or(1);
        if cnt == 0 {
            return None;
        }
        let sw_l = self.next_sw_id();
        let supported_dpis = self
            .transact(
                transport,
                device_index,
                build_dpi_get_sensor_dpi_list(device_index, dpi_idx, sw_l, 0),
                cancel,
            )
            .ok()
            .map(|p| parse_dpi_list(&p))
            .unwrap_or_default();
        let sw_v = self.next_sw_id();
        let (current_dpi, default_dpi) = self
            .transact(
                transport,
                device_index,
                build_dpi_get_sensor_dpi(device_index, dpi_idx, sw_v, 0),
                cancel,
            )
            .ok()
            .and_then(|p| parse_sensor_dpi(&p))?;

        Some(HidppDpiState {
            sensor_index: 0,
            current_dpi,
            default_dpi,
            supported_dpis,
        })
    }
}
