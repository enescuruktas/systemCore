//! Transport-aware device candidate correlation, opaque runtime IDs,
//! internal Windows device classification, and duplicate physical device preservation.
//!
//! Never merges two distinct physical devices solely because they share a VID:PID,
//! product name, display label, or Windows system base ContainerId.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use system_core::{
    BluetoothRadioState, BusType, Capability, CapabilityState, DeviceCategory, DeviceIdentity,
    DeviceRole, EndpointAccessState, HidInterfaceInfo, InterfaceKind, PairingState,
    PhysicalTransport, TelemetryValue, sha256_hex,
};

const SYSTEM_BASE_CONTAINER_ID: &str = "00000000-0000-0000-ffff-ffffffffffff";
const NULL_CONTAINER_ID: &str = "00000000-0000-0000-0000-000000000000";

/// Non-fatal subsystem enumeration error preserved alongside partial discovery results.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubsystemDiscoveryError {
    pub subsystem: String,
    pub message: String,
}

/// OS-independent representation of a WinRT Bluetooth Classic or LE device record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiscoveredBluetoothRecord {
    pub winrt_id: String,
    pub name: String,
    pub transport: PhysicalTransport,
    pub paired: PairingState,
    pub can_pair: bool,
    pub connected: Option<bool>,
    pub container_id: Option<String>,
    pub address_hash: Option<String>,
    pub is_keyboard_candidate: bool,
    pub keyboard_evidence: Vec<String>,
}

/// Unenriched raw hardware inventory collected during passive discovery.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RawDiscoverySnapshot {
    pub devices: Vec<DeviceIdentity>,
    pub bluetooth_radio_state: BluetoothRadioState,
    pub bluetooth_records: Vec<DiscoveredBluetoothRecord>,
    pub subsystem_errors: Vec<SubsystemDiscoveryError>,
    pub discovered_at_utc: String,
}

/// Endpoint capability & access summary attached to a public `DeviceCandidate`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EndpointSummary {
    pub interface_kind: InterfaceKind,
    pub access_state: EndpointAccessState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hid_info: Option<HidInterfaceInfo>,
    pub detail: String,
}

/// Backend-only Core Audio endpoint handle (never serialized to UI/diagnostics).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackendAudioEndpoint {
    pub endpoint_key: String,
    pub endpoint_id: String,
    pub data_flow: String,
    pub label: String,
    pub active: bool,
}

/// Backend-only physical handles kept strictly out of UI DTOs and public diagnostics.
#[derive(Debug, Clone, Default)]
pub struct BackendDeviceHandle {
    pub device_paths: Vec<String>,
    pub winrt_id: Option<String>,
    /// Backend-only 48-bit Bluetooth radio address parsed from PnP/WinRT for
    /// `FromBluetoothAddressAsync` fallback. Never serialized or exposed to UI/diagnostics.
    pub bluetooth_address: Option<u64>,
    pub audio_endpoints: Vec<BackendAudioEndpoint>,
    pub instance_ids: Vec<String>,
    pub container_id: Option<String>,
    pub address_hash: Option<String>,
    pub physical_key: String,
}

/// Public, privacy-safe physical device candidate presented to `system-app` and UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceCandidate {
    pub runtime_id: String,
    pub category: DeviceCategory,
    pub device_role: DeviceRole,
    pub display_label: String,
    pub vid: Option<u16>,
    pub pid: Option<u16>,
    pub manufacturer: Option<String>,
    pub driver_provider: Option<String>,
    pub model_name: Option<String>,
    pub transport: PhysicalTransport,
    pub interfaces: Vec<InterfaceKind>,
    pub endpoints: Vec<EndpointSummary>,
    pub pairing_state: PairingState,
    pub connected: Option<bool>,
    pub battery_percent: TelemetryValue<u8>,
    pub is_keyboard_candidate: bool,
    pub keyboard_evidence: Vec<String>,
    pub duplicate_model_group_size: usize,
    pub ambiguous_physical_identity: bool,
    pub correlation_evidence: Vec<String>,
}

/// Correlated candidate pairing its public summary with backend-only OS handles.
#[derive(Debug, Clone)]
pub struct CorrelatedCandidate {
    pub public: DeviceCandidate,
    pub backend: BackendDeviceHandle,
    pub raw_identities: Vec<DeviceIdentity>,
}

/// Normalizes a Windows ContainerId GUID and returns `None` for null or Windows
/// system-base container IDs (`{00000000-0000-0000-FFFF-FFFFFFFFFFFF}`).
#[must_use]
pub fn normalize_container_id(raw: &str) -> Option<String> {
    let clean = raw.trim().trim_matches(['{', '}']).to_ascii_lowercase();
    if clean.is_empty() || clean == SYSTEM_BASE_CONTAINER_ID || clean == NULL_CONTAINER_ID {
        None
    } else {
        Some(clean)
    }
}

/// Correlates raw PnP and WinRT records into distinct physical `CorrelatedCandidate` entries.
///
/// Grouping uses ONLY strong physical keys (`container_id`, hashed Bluetooth radio address,
/// `winrt_id`, `parent_instance_id`, or `instance_id`) and NEVER collapses two physical
/// devices solely by VID/PID, name, or Windows system base ContainerId.
pub fn correlate_candidates(
    snapshot: &RawDiscoverySnapshot,
    session_salt: &str,
) -> Vec<CorrelatedCandidate> {
    let mut groups: BTreeMap<String, GroupAccumulator> = BTreeMap::new();
    let mut container_to_key: BTreeMap<String, String> = BTreeMap::new();
    let mut addr_hash_to_key: BTreeMap<String, String> = BTreeMap::new();

    for bt in &snapshot.bluetooth_records {
        let norm_cid = bt.container_id.as_deref().and_then(normalize_container_id);
        let key = if let Some(cid) = &norm_cid {
            format!("container:{cid}")
        } else if let Some(ah) = bt.address_hash.as_deref().filter(|s| !s.is_empty()) {
            format!("bt_addr:{:?}:{ah}", bt.transport)
        } else {
            format!("winrt:{:?}:{}", bt.transport, bt.winrt_id)
        };
        if let Some(cid) = norm_cid {
            container_to_key.entry(cid).or_insert_with(|| key.clone());
        }
        if let Some(ah) = bt.address_hash.as_deref().filter(|s| !s.is_empty()) {
            addr_hash_to_key
                .entry(ah.to_string())
                .or_insert_with(|| key.clone());
        }
        let entry = groups
            .entry(key.clone())
            .or_insert_with(|| GroupAccumulator::new(key));
        entry.bt_records.push(bt.clone());
    }

    for dev in &snapshot.devices {
        let norm_cid = dev.container_id.as_deref().and_then(normalize_container_id);
        let bt_addr_hash = extract_pnp_bt_address_hash(dev);

        let key = if let Some(cid) = &norm_cid
            && let Some(existing) = container_to_key.get(cid)
        {
            existing.clone()
        } else if let Some(ah) = &bt_addr_hash
            && let Some(existing) = addr_hash_to_key.get(ah)
        {
            existing.clone()
        } else {
            let k = physical_key_for_pnp(dev, norm_cid.as_deref());
            if let Some(cid) = norm_cid {
                container_to_key.entry(cid).or_insert_with(|| k.clone());
            }
            if let Some(ah) = bt_addr_hash {
                addr_hash_to_key.entry(ah).or_insert_with(|| k.clone());
            }
            k
        };

        let entry = groups
            .entry(key.clone())
            .or_insert_with(|| GroupAccumulator::new(key));
        entry.pnp_nodes.push(dev.clone());
    }

    let mut correlated: Vec<CorrelatedCandidate> = groups
        .into_values()
        .map(|acc| build_candidate(acc, session_salt))
        .collect();

    // Detect duplicate identical physical peripherals without merging them.
    let mut model_counts: BTreeMap<(PhysicalTransport, Option<u16>, Option<u16>, String), usize> =
        BTreeMap::new();
    for c in &correlated {
        if c.public.device_role != DeviceRole::Peripheral {
            continue;
        }
        let sig = (
            c.public.transport,
            c.public.vid,
            c.public.pid,
            c.public.display_label.to_ascii_lowercase(),
        );
        *model_counts.entry(sig).or_insert(0) += 1;
    }

    for c in &mut correlated {
        if c.public.device_role != DeviceRole::Peripheral {
            continue;
        }
        let sig = (
            c.public.transport,
            c.public.vid,
            c.public.pid,
            c.public.display_label.to_ascii_lowercase(),
        );
        let count = model_counts.get(&sig).copied().unwrap_or(1);
        c.public.duplicate_model_group_size = count;
        if count > 1 && c.backend.container_id.is_none() && c.backend.winrt_id.is_none() {
            c.public.ambiguous_physical_identity = true;
        }
    }

    correlated.sort_by(|a, b| {
        b.public
            .is_keyboard_candidate
            .cmp(&a.public.is_keyboard_candidate)
            .then_with(|| a.public.device_role.cmp(&b.public.device_role))
            .then_with(|| a.public.display_label.cmp(&b.public.display_label))
            .then_with(|| a.public.runtime_id.cmp(&b.public.runtime_id))
    });

    correlated
}

struct GroupAccumulator {
    physical_key: String,
    pnp_nodes: Vec<DeviceIdentity>,
    bt_records: Vec<DiscoveredBluetoothRecord>,
}

impl GroupAccumulator {
    fn new(physical_key: String) -> Self {
        Self {
            physical_key,
            pnp_nodes: Vec::new(),
            bt_records: Vec::new(),
        }
    }
}

fn physical_key_for_pnp(dev: &DeviceIdentity, norm_cid: Option<&str>) -> String {
    if let Some(cid) = norm_cid {
        return format!("container:{cid}");
    }
    if let Some(parent) = dev
        .parent_instance_id
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        && !is_root_enumerator_parent(parent)
    {
        return format!("parent:{}", parent.to_ascii_uppercase());
    }
    format!("instance:{}", dev.instance_id.to_ascii_uppercase())
}

fn is_root_enumerator_parent(parent: &str) -> bool {
    let upper = parent.to_ascii_uppercase();
    upper.starts_with("HTREE\\ROOT\\")
        || upper.starts_with("ROOT\\")
        || upper.starts_with("ACPI_HAL\\")
}

fn extract_pnp_bt_address_u64(dev: &DeviceIdentity) -> Option<u64> {
    if let Some(bt) = &dev.bluetooth
        && let Some(addr) = &bt.address
        && let Some(hex) = normalize_12_hex(addr)
        && hex != "00805f9b34fb"
    {
        return u64::from_str_radix(&hex, 16).ok();
    }

    let upper = dev.instance_id.to_ascii_uppercase();
    // Standard Windows Bluetooth PnP nodes (`BTH\...`, `BTHLE\DEV_<12HEX>`, `BTHLEDEVICE\...`)
    // and HOGP BLE HID nodes (`HID\{00001812-0000-1000-8000-00805F9B34FB}_DEV_VID&..._<12HEX>&COLxx`).
    let is_bt_pnp = upper.starts_with("BTH")
        || upper.contains("00001812-0000-1000-8000-00805F9B34FB")
        || dev.bus_type == BusType::Bluetooth;
    if !is_bt_pnp {
        return None;
    }

    let search_tail = if let Some(pos) = upper.find("DEV_") {
        &upper[pos + 4..]
    } else if let Some(pos) = upper.find('}') {
        &upper[pos + 1..]
    } else {
        upper.as_str()
    };

    for seg in search_tail.split(['_', '\\', '&']) {
        if seg.len() == 12
            && seg.chars().all(|c| c.is_ascii_hexdigit())
            && !seg.eq_ignore_ascii_case("00805F9B34FB")
            && let Ok(val) = u64::from_str_radix(seg, 16)
        {
            return Some(val);
        }
    }
    None
}

fn extract_pnp_bt_address_hash(dev: &DeviceIdentity) -> Option<String> {
    extract_pnp_bt_address_u64(dev).map(|addr| sha256_hex(format!("{addr:012x}").as_bytes()))
}

fn normalize_12_hex(raw: &str) -> Option<String> {
    let hex: String = raw
        .chars()
        .filter(|c| c.is_ascii_hexdigit())
        .map(|c| c.to_ascii_lowercase())
        .collect();
    if hex.len() == 12 { Some(hex) } else { None }
}

fn classify_pnp_endpoint_access(dev: &DeviceIdentity) -> (EndpointAccessState, bool) {
    let transfer_caps = [
        dev.capabilities.get(&Capability::HidReportRead),
        dev.capabilities.get(&Capability::HidReportWrite),
        dev.capabilities.get(&Capability::HidFeatureReport),
    ];
    let desc_cap = dev.capabilities.get(&Capability::HidDescriptorRead);
    let descriptor_readable = matches!(desc_cap, CapabilityState::Supported { .. });

    if transfer_caps
        .iter()
        .any(|state| matches!(state, CapabilityState::Supported { .. }))
    {
        return (EndpointAccessState::Accessible, false);
    }
    if transfer_caps
        .iter()
        .any(|state| matches!(state, CapabilityState::AccessDenied { .. }))
    {
        return (EndpointAccessState::AccessDenied, descriptor_readable);
    }
    if descriptor_readable {
        return (EndpointAccessState::Accessible, false);
    }
    if matches!(desc_cap, CapabilityState::AccessDenied { .. }) {
        return (EndpointAccessState::AccessDenied, false);
    }
    if transfer_caps
        .iter()
        .all(|state| matches!(state, CapabilityState::Unsupported { .. }))
    {
        return (EndpointAccessState::Unavailable, false);
    }
    if dev.device_path.is_some() {
        (EndpointAccessState::Accessible, false)
    } else {
        (EndpointAccessState::Unknown, false)
    }
}

fn build_candidate(acc: GroupAccumulator, session_salt: &str) -> CorrelatedCandidate {
    let runtime_hash = sha256_hex(format!("{session_salt}|{}", acc.physical_key).as_bytes());
    let runtime_id = format!("dev_{}", &runtime_hash[..12]);

    let mut interfaces = Vec::new();
    let mut endpoints = Vec::new();
    let mut device_paths = Vec::new();
    let mut audio_endpoints = Vec::new();
    let mut instance_ids = Vec::new();
    let mut correlation_evidence = Vec::new();
    let mut keyboard_evidence = Vec::new();
    let mut is_keyboard_candidate = false;
    let mut is_mouse_candidate = false;
    let mut is_audio_peripheral = false;

    let mut vid = None;
    let mut pid = None;
    let mut manufacturer = None;
    let mut driver_provider = None;
    let mut model_name = None;
    let mut display_label = None;
    let mut fallback_pnp_label = None;
    let mut container_id = None;
    let mut bluetooth_address: Option<u64> = None;
    let mut battery_percent =
        TelemetryValue::unavailable("Battery telemetry not queried or unavailable");

    for dev in &acc.pnp_nodes {
        instance_ids.push(dev.instance_id.clone());
        if bluetooth_address.is_none() {
            bluetooth_address = extract_pnp_bt_address_u64(dev);
        }
        if let Some(path) = &dev.device_path
            && !device_paths.contains(path)
        {
            device_paths.push(path.clone());
        }
        if container_id.is_none() {
            container_id = dev.container_id.as_deref().and_then(normalize_container_id);
        }
        if vid.is_none() {
            vid = dev.vid;
        }
        if pid.is_none() {
            pid = dev.pid;
        }

        // Separate OS/inbox driver provider from actual hardware manufacturer.
        if let Some(prov) = dev
            .driver
            .provider
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            && driver_provider.is_none()
        {
            driver_provider = Some(prov.trim().to_string());
        }
        if let Some(mfg) = dev.manufacturer.as_deref().filter(|s| !s.trim().is_empty()) {
            if is_os_driver_provider(mfg) {
                if driver_provider.is_none() {
                    driver_provider = Some(mfg.trim().to_string());
                }
            } else if manufacturer.is_none() {
                manufacturer = Some(mfg.trim().to_string());
            }
        }

        if model_name.is_none() {
            model_name = dev
                .product
                .clone()
                .filter(|s| !is_generic_windows_string(s));
        }
        if display_label.is_none() {
            display_label = dev
                .product
                .clone()
                .or_else(|| dev.friendly_name.clone())
                .filter(|s| !is_generic_windows_string(s));
        }
        if fallback_pnp_label.is_none() {
            fallback_pnp_label = dev
                .product
                .clone()
                .or_else(|| dev.friendly_name.clone())
                .filter(|s| !s.trim().is_empty());
        }

        let iface_kind = match dev.bus_type {
            BusType::Hid => InterfaceKind::Hid,
            BusType::Audio => InterfaceKind::Audio,
            BusType::Usb => InterfaceKind::UsbRaw,
            BusType::Bluetooth => InterfaceKind::Hid,
            BusType::PnpOther | BusType::Unknown => InterfaceKind::Unknown,
        };
        if !interfaces.contains(&iface_kind) {
            interfaces.push(iface_kind);
        }

        let (access_state, metadata_only_transfer_denied) = classify_pnp_endpoint_access(dev);

        if let Some(hid) = &dev.hid {
            if hid.usage_page == 0x0001 && hid.usage == 0x0006 {
                is_keyboard_candidate = true;
                keyboard_evidence.push("HID Usage 0x0001:0x0006 (Keyboard)".to_string());
            } else if hid.usage_page == 0x0001 && hid.usage == 0x0002 {
                is_mouse_candidate = true;
            }
            let usage_prefix = if hid.usage_page >= 0xFF00 {
                "Vendor HID usage"
            } else {
                "HID usage"
            };
            let suffix = if metadata_only_transfer_denied {
                " [descriptor readable; report transfer access denied]"
            } else {
                ""
            };
            endpoints.push(EndpointSummary {
                interface_kind: iface_kind,
                access_state,
                hid_info: Some(hid.clone()),
                detail: format!(
                    "{usage_prefix} {:04X}:{:04X} (In {}B / Out {}B / Feat {}B){suffix}",
                    hid.usage_page,
                    hid.usage,
                    hid.input_report_byte_length,
                    hid.output_report_byte_length,
                    hid.feature_report_byte_length
                ),
            });
        } else {
            if dev.bus_type == BusType::Audio && is_external_audio_pnp(dev) {
                is_audio_peripheral = true;
            }
            if let Some(audio) = &dev.audio {
                let flow_slug = if audio.data_flow.eq_ignore_ascii_case("Capture") {
                    "capture"
                } else {
                    "render"
                };
                let key = format!("{flow_slug}_{}", audio_endpoints.len());
                audio_endpoints.push(BackendAudioEndpoint {
                    endpoint_key: key,
                    endpoint_id: audio.endpoint_id.clone(),
                    data_flow: audio.data_flow.clone(),
                    label: dev
                        .friendly_name
                        .clone()
                        .or_else(|| dev.product.clone())
                        .unwrap_or_else(|| format!("Audio {}", audio.data_flow)),
                    active: audio.state.eq_ignore_ascii_case("Active"),
                });
            }
            endpoints.push(EndpointSummary {
                interface_kind: iface_kind,
                access_state,
                hid_info: None,
                detail: format!("{} ({})", dev.device_class, dev.bus_type),
            });
        }

        if let Some(bt) = &dev.bluetooth
            && bt.battery_percent.is_measured()
        {
            battery_percent = bt.battery_percent.clone();
        }
    }

    let mut winrt_id = None;
    let mut address_hash = None;
    let mut pairing_state = PairingState::Unknown;
    let mut connected = None;
    let mut bt_transport = None;

    for bt in &acc.bt_records {
        winrt_id = Some(bt.winrt_id.clone());
        address_hash = bt.address_hash.clone();
        pairing_state = bt.paired;
        connected = bt.connected;
        bt_transport = Some(bt.transport);
        if container_id.is_none() {
            container_id = bt.container_id.as_deref().and_then(normalize_container_id);
        }
        // Prefer real WinRT Bluetooth name over generic localized inbox HID labels.
        if !bt.name.trim().is_empty() && !is_generic_windows_string(&bt.name) {
            if display_label.is_none() {
                display_label = Some(bt.name.clone());
            }
            if model_name.is_none() {
                model_name = Some(bt.name.clone());
            }
        }
        if bt.is_keyboard_candidate {
            is_keyboard_candidate = true;
        }
        for ev in &bt.keyboard_evidence {
            if !keyboard_evidence.contains(ev) {
                keyboard_evidence.push(ev.clone());
            }
        }
        if !interfaces.contains(&InterfaceKind::Gatt)
            && bt.transport == PhysicalTransport::BluetoothLe
        {
            interfaces.push(InterfaceKind::Gatt);
        }
        endpoints.push(EndpointSummary {
            interface_kind: if bt.transport == PhysicalTransport::BluetoothLe {
                InterfaceKind::Gatt
            } else {
                InterfaceKind::Hid
            },
            access_state: if bt.paired == PairingState::Paired {
                EndpointAccessState::Accessible
            } else {
                EndpointAccessState::Unavailable
            },
            hid_info: None,
            detail: format!("WinRT {} ({:?})", bt.transport, bt.paired),
        });
    }

    if address_hash.is_none()
        && let Some(addr) = bluetooth_address
    {
        address_hash = Some(sha256_hex(format!("{addr:012x}").as_bytes()));
    }

    let transport = classify_physical_transport(&acc.pnp_nodes, bt_transport);
    if transport == PhysicalTransport::Usb || transport == PhysicalTransport::Receiver {
        pairing_state = PairingState::Paired;
        connected = Some(true);
    }

    let category = if is_keyboard_candidate {
        DeviceCategory::Keyboard
    } else if is_mouse_candidate {
        DeviceCategory::Mouse
    } else if is_audio_peripheral
        || (acc.pnp_nodes.iter().any(|d| d.bus_type == BusType::Audio)
            && matches!(
                transport,
                PhysicalTransport::Usb
                    | PhysicalTransport::Receiver
                    | PhysicalTransport::BluetoothClassic
                    | PhysicalTransport::BluetoothLe
            ))
    {
        DeviceCategory::Headset
    } else {
        DeviceCategory::Other
    };

    let device_role = classify_device_role(&acc.pnp_nodes, &acc.bt_records, transport, category);

    if container_id.is_some() {
        correlation_evidence.push("Grouped by Windows ContainerId".to_string());
    } else if address_hash.is_some() {
        correlation_evidence.push("Correlated by hashed Bluetooth address".to_string());
    } else if winrt_id.is_some() {
        correlation_evidence.push("Identified by WinRT Bluetooth AssociationId".to_string());
    } else {
        correlation_evidence.push("Identified by PnP instance topology".to_string());
    }

    let fallback_label = match (vid, pid) {
        (Some(v), Some(p)) => fallback_pnp_label
            .map(|l| format!("{l} ({v:04X}:{p:04X})"))
            .unwrap_or_else(|| format!("Device {v:04X}:{p:04X}")),
        _ => fallback_pnp_label.unwrap_or_else(|| format!("{transport} Device")),
    };

    CorrelatedCandidate {
        public: DeviceCandidate {
            runtime_id,
            category,
            device_role,
            display_label: display_label.unwrap_or(fallback_label),
            vid,
            pid,
            manufacturer,
            driver_provider,
            model_name,
            transport,
            interfaces,
            endpoints,
            pairing_state,
            connected,
            battery_percent,
            is_keyboard_candidate,
            keyboard_evidence,
            duplicate_model_group_size: 1,
            ambiguous_physical_identity: false,
            correlation_evidence,
        },
        backend: BackendDeviceHandle {
            device_paths,
            winrt_id,
            bluetooth_address,
            audio_endpoints,
            instance_ids,
            container_id,
            address_hash,
            physical_key: acc.physical_key,
        },
        raw_identities: acc.pnp_nodes,
    }
}

fn classify_physical_transport(
    pnp_nodes: &[DeviceIdentity],
    bt_transport: Option<PhysicalTransport>,
) -> PhysicalTransport {
    if let Some(bt) = bt_transport {
        return bt;
    }
    // HOGP enumerations can contain only HID child nodes, without a BTHLE parent.
    if pnp_nodes.iter().any(|d| {
        d.instance_id
            .to_ascii_uppercase()
            .starts_with(r"HID\{00001812-0000-1000-8000-00805F9B34FB}")
    }) {
        return PhysicalTransport::BluetoothLe;
    }
    let is_usb_hub = pnp_nodes.iter().any(|d| {
        let up = d.instance_id.to_ascii_uppercase();
        up.starts_with("USB\\ROOT_HUB") || up.contains("CLASS_09")
    });
    if is_usb_hub {
        return PhysicalTransport::Usb;
    }

    let has_bt_pnp = pnp_nodes.iter().any(|d| {
        d.bus_type == BusType::Bluetooth || d.instance_id.to_ascii_uppercase().starts_with("BTH")
    });
    if has_bt_pnp {
        let is_le = pnp_nodes
            .iter()
            .any(|d| d.instance_id.to_ascii_uppercase().contains("BTHLE"));
        return if is_le {
            PhysicalTransport::BluetoothLe
        } else {
            PhysicalTransport::BluetoothClassic
        };
    }

    let looks_like_receiver = pnp_nodes.iter().any(|d| {
        let label = d.product.as_deref().unwrap_or("").to_ascii_lowercase();
        let friendly = d
            .friendly_name
            .as_deref()
            .unwrap_or("")
            .to_ascii_lowercase();
        label.contains("2.4g")
            || label.contains("dongle")
            || label.contains("receiver")
            || friendly.contains("2.4g")
            || friendly.contains("wireless receiver")
    });
    if looks_like_receiver {
        return PhysicalTransport::Receiver;
    }

    let has_usb_evidence = pnp_nodes.iter().any(|d| {
        if matches!(d.bus_type, BusType::Usb | BusType::Hid) {
            return true;
        }
        // Audio endpoints are ONLY USB if backed by USB PnP evidence, never HDAUDIO/virtual audio.
        if d.bus_type == BusType::Audio {
            return is_external_audio_pnp(d);
        }
        false
    });
    if has_usb_evidence {
        return PhysicalTransport::Usb;
    }

    PhysicalTransport::Unknown
}

fn classify_device_role(
    pnp_nodes: &[DeviceIdentity],
    bt_records: &[DiscoveredBluetoothRecord],
    transport: PhysicalTransport,
    category: DeviceCategory,
) -> DeviceRole {
    if pnp_nodes.iter().all(|d| {
        let up = d.instance_id.to_ascii_uppercase();
        let svc = d
            .driver
            .service
            .as_deref()
            .unwrap_or("")
            .to_ascii_lowercase();
        up.starts_with("USB\\ROOT_HUB")
            || up.contains("USB\\CLASS_09")
            || svc == "usbhub"
            || svc == "usbhub3"
            || up.starts_with("BTH\\MS_")
    }) && !pnp_nodes.is_empty()
        && bt_records.is_empty()
    {
        return DeviceRole::HubOrController;
    }

    if bt_records.is_empty()
        && !pnp_nodes.is_empty()
        && pnp_nodes.iter().all(|d| {
            let up = d.instance_id.to_ascii_uppercase();
            (up.starts_with("BTHENUM\\{") || up.starts_with("BTHLEDEVICE\\"))
                && d.hid.is_none()
                && d.vid.is_none()
        })
    {
        return DeviceRole::ServiceNode;
    }

    if bt_records.is_empty()
        && !pnp_nodes.is_empty()
        && pnp_nodes.iter().all(|d| {
            let up = d.instance_id.to_ascii_uppercase();
            up.starts_with("HDAUDIO\\")
                || up.starts_with("ACPI\\")
                || up.starts_with("ROOT\\")
                || up.starts_with("SWD\\")
                || up.starts_with("UMB\\")
                || up.starts_with("DISPLAY\\")
                || (d.bus_type == BusType::Audio && transport == PhysicalTransport::Unknown)
        })
    {
        return DeviceRole::InternalSystem;
    }

    if bt_records.is_empty()
        && category == DeviceCategory::Other
        && pnp_nodes.iter().all(|d| {
            d.hid
                .as_ref()
                .is_some_and(|h| h.usage_page == 0x0001 && h.usage == 0x0080)
        })
    {
        return DeviceRole::InternalSystem;
    }

    DeviceRole::Peripheral
}

fn is_external_audio_pnp(dev: &DeviceIdentity) -> bool {
    let up = dev.instance_id.to_ascii_uppercase();
    up.contains("USB\\")
        || up.contains("BTH")
        || dev.hardware_ids.iter().any(|h| {
            let hu = h.to_ascii_uppercase();
            hu.contains("USB\\") || hu.contains("BTH")
        })
}

fn is_os_driver_provider(s: &str) -> bool {
    let lower = s.trim().to_ascii_lowercase();
    lower == "microsoft"
        || lower == "microsoft corporation"
        || lower.starts_with("(standart")
        || lower.starts_with("(standard")
        || lower == "generic"
        || lower == "genel"
}

fn is_generic_windows_string(s: &str) -> bool {
    let lower = s.trim().to_ascii_lowercase();
    lower.is_empty()
        || lower.starts_with("(standart")
        || lower.starts_with("(standard")
        || lower.contains("usb bileşik")
        || lower.contains("usb composite")
        || lower.contains("hid-compliant")
        || lower.contains("hid uyumlu")
        || lower.contains("hid klavye")
        || lower.contains("hid keyboard")
        || lower.contains("bluetooth low energy gatt compliant")
        || lower.contains("microsoft bluetooth")
}

#[cfg(test)]
mod tests {
    use super::*;
    use system_core::{BluetoothDeviceInfo, CapabilityMap, DeviceClass, DriverInfo};

    fn make_ble_record(id: &str, name: &str, container: Option<&str>) -> DiscoveredBluetoothRecord {
        DiscoveredBluetoothRecord {
            winrt_id: id.to_string(),
            name: name.to_string(),
            transport: PhysicalTransport::BluetoothLe,
            paired: PairingState::Paired,
            can_pair: false,
            connected: Some(true),
            container_id: container.map(ToString::to_string),
            address_hash: None,
            is_keyboard_candidate: true,
            keyboard_evidence: vec!["AEP category=Input.Keyboard".to_string()],
        }
    }

    #[test]
    fn duplicate_physical_devices_never_merge_and_are_flagged() {
        let snap = RawDiscoverySnapshot {
            bluetooth_records: vec![
                make_ble_record(
                    "btle#dev_a",
                    "AULA F87 Pro",
                    Some("{00000000-0000-4000-8000-000000000001}"),
                ),
                make_ble_record(
                    "btle#dev_b",
                    "AULA F87 Pro",
                    Some("{00000000-0000-4000-8000-000000000002}"),
                ),
            ],
            ..Default::default()
        };

        let candidates = correlate_candidates(&snap, "session-1");
        assert_eq!(candidates.len(), 2);
        assert_ne!(
            candidates[0].public.runtime_id,
            candidates[1].public.runtime_id
        );
        assert_eq!(candidates[0].public.duplicate_model_group_size, 2);
        assert_eq!(candidates[1].public.duplicate_model_group_size, 2);
    }

    #[test]
    fn usb_devices_without_container_id_never_merge_by_vid_pid() {
        let make_usb = |inst: &str| DeviceIdentity {
            bus_type: BusType::Hid,
            device_class: DeviceClass::HidInterface,
            vid: Some(0x258A),
            pid: Some(0x010C),
            manufacturer: Some("BY Tech".into()),
            product: Some("Gaming Keyboard".into()),
            friendly_name: None,
            serial_number: None,
            instance_id: inst.to_string(),
            device_path: Some(format!("mock://{inst}")),
            parent_instance_id: None,
            container_id: None,
            hardware_ids: vec![],
            driver: DriverInfo::default(),
            hid: None,
            audio: None,
            bluetooth: None,
            matched_profile: None,
            capabilities: CapabilityMap::new(),
        };

        let snap = RawDiscoverySnapshot {
            devices: vec![
                make_usb(r"HID\VID_258A&PID_010C\UNIT_1"),
                make_usb(r"HID\VID_258A&PID_010C\UNIT_2"),
            ],
            ..Default::default()
        };

        let candidates = correlate_candidates(&snap, "session-1");
        assert_eq!(candidates.len(), 2);
        assert!(candidates[0].public.ambiguous_physical_identity);
        assert!(!candidates[0].public.runtime_id.contains("UNIT_1"));
    }

    #[test]
    fn separates_bluetooth_classic_from_ble() {
        let mut classic = make_ble_record("bth#classic", "Test KBD", None);
        classic.transport = PhysicalTransport::BluetoothClassic;
        let ble = make_ble_record("btle#le", "Test KBD", None);

        let snap = RawDiscoverySnapshot {
            bluetooth_records: vec![classic, ble],
            ..Default::default()
        };
        let candidates = correlate_candidates(&snap, "salt");
        assert_eq!(candidates.len(), 2);
        let transports: Vec<_> = candidates.iter().map(|c| c.public.transport).collect();
        assert!(transports.contains(&PhysicalTransport::BluetoothClassic));
        assert!(transports.contains(&PhysicalTransport::BluetoothLe));
    }

    #[test]
    fn system_base_container_never_merges_root_hub_with_internal_audio_or_bt() {
        let base_cid = Some("{00000000-0000-0000-FFFF-FFFFFFFFFFFF}".to_string());
        let root_hub = DeviceIdentity {
            bus_type: BusType::Usb,
            device_class: DeviceClass::UsbDevice,
            vid: None,
            pid: None,
            manufacturer: Some("(Standart USB Ana Bilgisayar Denetleyicisi)".into()),
            product: Some("USB Kök Hub (USB 3.0)".into()),
            friendly_name: None,
            serial_number: None,
            instance_id: r"USB\ROOT_HUB30\SYNTHETIC_0".into(),
            device_path: None,
            parent_instance_id: None,
            container_id: base_cid.clone(),
            hardware_ids: vec![],
            driver: DriverInfo {
                service: Some("USBHUB3".into()),
                ..Default::default()
            },
            hid: None,
            audio: None,
            bluetooth: None,
            matched_profile: None,
            capabilities: CapabilityMap::new(),
        };
        let internal_audio = DeviceIdentity {
            bus_type: BusType::Audio,
            device_class: DeviceClass::AudioEndpoint,
            vid: None,
            pid: None,
            manufacturer: None,
            product: Some("Speakers (Realtek Audio)".into()),
            friendly_name: None,
            serial_number: None,
            instance_id: r"SWD\MMDEVAPI\{00000000-0000-0000-0000-000000000099}".into(),
            device_path: None,
            parent_instance_id: None,
            container_id: base_cid,
            hardware_ids: vec![r"HDAUDIO\FUNC_01".into()],
            driver: DriverInfo::default(),
            hid: None,
            audio: None,
            bluetooth: None,
            matched_profile: None,
            capabilities: CapabilityMap::new(),
        };

        let snap = RawDiscoverySnapshot {
            devices: vec![root_hub, internal_audio],
            ..Default::default()
        };
        let candidates = correlate_candidates(&snap, "salt");
        assert_eq!(candidates.len(), 2);
        let hub = candidates
            .iter()
            .find(|c| c.public.display_label.contains("Hub"))
            .unwrap();
        assert_eq!(hub.public.device_role, DeviceRole::HubOrController);
        assert_eq!(hub.public.transport, PhysicalTransport::Usb);

        let aud = candidates
            .iter()
            .find(|c| c.public.display_label.contains("Realtek"))
            .unwrap();
        assert_eq!(aud.public.device_role, DeviceRole::InternalSystem);
        assert_eq!(aud.public.transport, PhysicalTransport::Unknown);
    }

    #[test]
    fn correlates_bthle_pnp_keyboard_with_winrt_and_separates_driver_provider() {
        let bt_pnp = DeviceIdentity {
            bus_type: BusType::Bluetooth,
            device_class: DeviceClass::BluetoothDevice,
            vid: Some(0x3554),
            pid: Some(0xFA07),
            manufacturer: Some("Microsoft".into()),
            product: Some("HID Klavye Aygıtı".into()),
            friendly_name: Some("HID Klavye Aygıtı".into()),
            serial_number: None,
            instance_id: r"BTHLEDEVICE\{00001812-0000-1000-8000-00805F9B34FB}_DEV_001122334455\7&1"
                .into(),
            device_path: None,
            parent_instance_id: None,
            container_id: Some("{00000000-0000-4000-8000-00000000F87B}".into()),
            hardware_ids: vec![],
            driver: DriverInfo {
                provider: Some("Microsoft".into()),
                ..Default::default()
            },
            hid: None,
            audio: None,
            bluetooth: Some(BluetoothDeviceInfo {
                address: None,
                connected: Some(true),
                battery_percent: TelemetryValue::measured(100, "Windows PnP"),
            }),
            matched_profile: None,
            capabilities: CapabilityMap::new(),
        };

        let mut winrt = make_ble_record(
            "BluetoothLE#synthetic-00:11:22:33:44:55",
            "Generic BLE Mechanical Keyboard",
            Some("00000000-0000-4000-8000-00000000f87b"),
        );
        winrt.address_hash = Some(sha256_hex(b"001122334455"));

        let snap = RawDiscoverySnapshot {
            devices: vec![bt_pnp],
            bluetooth_records: vec![winrt],
            ..Default::default()
        };
        let candidates = correlate_candidates(&snap, "salt");
        assert_eq!(candidates.len(), 1);
        let c = &candidates[0];
        assert_eq!(c.public.device_role, DeviceRole::Peripheral);
        assert_eq!(c.public.category, DeviceCategory::Keyboard);
        assert_eq!(c.public.transport, PhysicalTransport::BluetoothLe);
        assert!(c.public.interfaces.contains(&InterfaceKind::Gatt));
        assert!(c.backend.winrt_id.is_some());
        assert_eq!(c.public.display_label, "Generic BLE Mechanical Keyboard");
        assert_eq!(c.public.manufacturer, None);
        assert_eq!(c.public.driver_provider.as_deref(), Some("Microsoft"));
    }

    #[test]
    fn vendor_hid_input_output_collection_without_feature_report_is_accessible() {
        let mut caps = CapabilityMap::new();
        caps.set(
            Capability::HidReportRead,
            CapabilityState::supported_with("Input report 20 bytes"),
        );
        caps.set(
            Capability::HidReportWrite,
            CapabilityState::supported_with("Output report 20 bytes"),
        );
        caps.set(
            Capability::HidFeatureReport,
            CapabilityState::unsupported("No feature reports declared"),
        );

        let vendor_col = DeviceIdentity {
            bus_type: BusType::Hid,
            device_class: DeviceClass::HidInterface,
            vid: Some(0x1234),
            pid: Some(0x5678),
            manufacturer: Some("Microsoft".into()),
            product: Some("HID-compliant vendor-defined device".into()),
            friendly_name: None,
            serial_number: None,
            instance_id: r"HID\{00001812-0000-1000-8000-00805F9B34FB}_DEV_VID&021234_PID&5678_REV&0100_001122334455&COL02\8&1"
                .into(),
            device_path: Some(r"\\?\hid#synthetic_col02".into()),
            parent_instance_id: None,
            container_id: Some("{00000000-0000-4000-8000-00000000F87C}".into()),
            hardware_ids: vec![],
            driver: DriverInfo::default(),
            hid: Some(HidInterfaceInfo {
                usage_page: 0xFF02,
                usage: 0x0002,
                input_report_byte_length: 20,
                output_report_byte_length: 20,
                feature_report_byte_length: 0,
                descriptor_source: Some(system_core::DescriptorSource::WindowsHidApiReconstructed),
                ..Default::default()
            }),
            audio: None,
            bluetooth: None,
            matched_profile: None,
            capabilities: caps,
        };

        let snap = RawDiscoverySnapshot {
            devices: vec![vendor_col],
            ..Default::default()
        };
        let candidates = correlate_candidates(&snap, "salt");
        assert_eq!(candidates.len(), 1);
        let c = &candidates[0];
        assert_eq!(c.backend.bluetooth_address, Some(0x0011_2233_4455));
        assert_eq!(c.public.endpoints.len(), 1);
        assert_eq!(
            c.public.endpoints[0].access_state,
            EndpointAccessState::Accessible
        );
        assert!(
            c.public.endpoints[0]
                .detail
                .starts_with("Vendor HID usage FF02:0002")
        );
        // Verify raw Bluetooth address is never exposed in public DeviceCandidate fields.
        let debug_repr = format!("{:?}", c.public);
        assert!(!debug_repr.contains("001122334455"));
    }

    #[test]
    fn descriptor_readable_but_transfer_denied_hid_interface_is_marked_access_denied() {
        let mut caps = CapabilityMap::new();
        caps.set(
            Capability::HidDescriptorRead,
            CapabilityState::supported_with("Preparsed caps available"),
        );
        caps.set(
            Capability::HidReportRead,
            CapabilityState::access_denied("Exclusive OS keyboard handle"),
        );
        caps.set(
            Capability::HidReportWrite,
            CapabilityState::access_denied("Exclusive OS keyboard handle"),
        );

        let kbd_col = DeviceIdentity {
            bus_type: BusType::Hid,
            device_class: DeviceClass::HidInterface,
            vid: Some(0x046D),
            pid: Some(0xC33F),
            manufacturer: Some("Contoso Peripherals".into()),
            product: Some("Contoso Mechanical USB Keyboard".into()),
            friendly_name: None,
            serial_number: None,
            instance_id: r"HID\VID_046D&PID_C33F&MI_00\7&SYNTHETIC_KBD".into(),
            device_path: Some(r"\\?\hid#synthetic_kbd".into()),
            parent_instance_id: None,
            container_id: Some("{00000000-0000-4000-8000-00000000AA01}".into()),
            hardware_ids: vec![],
            driver: DriverInfo::default(),
            hid: Some(HidInterfaceInfo {
                usage_page: 0x0001,
                usage: 0x0006,
                input_report_byte_length: 9,
                output_report_byte_length: 2,
                feature_report_byte_length: 0,
                descriptor_source: Some(system_core::DescriptorSource::WindowsPreparsedCapsOnly),
                ..Default::default()
            }),
            audio: None,
            bluetooth: None,
            matched_profile: None,
            capabilities: caps,
        };

        let snap = RawDiscoverySnapshot {
            devices: vec![kbd_col],
            ..Default::default()
        };
        let candidates = correlate_candidates(&snap, "salt");
        assert_eq!(candidates.len(), 1);
        let ep = &candidates[0].public.endpoints[0];
        assert_eq!(ep.access_state, EndpointAccessState::AccessDenied);
        assert!(
            ep.detail
                .contains("descriptor readable; report transfer access denied")
        );
    }

    #[test]
    fn classifies_generic_usb_keyboard_mouse_and_headset_independently() {
        let make_hid = |vid, pid, product: &str, up, u, cid: &str, inst: &str| DeviceIdentity {
            bus_type: BusType::Hid,
            device_class: DeviceClass::HidInterface,
            vid: Some(vid),
            pid: Some(pid),
            manufacturer: Some("Fabrikam".into()),
            product: Some(product.into()),
            friendly_name: None,
            serial_number: None,
            instance_id: inst.into(),
            device_path: Some(format!("mock://{inst}")),
            parent_instance_id: None,
            container_id: Some(cid.into()),
            hardware_ids: vec![],
            driver: DriverInfo::default(),
            hid: Some(HidInterfaceInfo {
                usage_page: up,
                usage: u,
                input_report_byte_length: 8,
                output_report_byte_length: 0,
                feature_report_byte_length: 0,
                ..Default::default()
            }),
            audio: None,
            bluetooth: None,
            matched_profile: None,
            capabilities: CapabilityMap::new(),
        };

        let usb_kbd = make_hid(
            0x3434,
            0x0281,
            "Keychron-Style USB Keyboard",
            0x0001,
            0x0006,
            "{00000000-0000-4000-8000-00000000BB01}",
            r"HID\VID_3434&PID_0281\SYNTH_1",
        );
        let usb_mouse = make_hid(
            0x046D,
            0xC092,
            "Optical Gaming Mouse",
            0x0001,
            0x0002,
            "{00000000-0000-4000-8000-00000000BB02}",
            r"HID\VID_046D&PID_C092\SYNTH_2",
        );
        let usb_headset = DeviceIdentity {
            bus_type: BusType::Audio,
            device_class: DeviceClass::AudioEndpoint,
            vid: Some(0x1B1C),
            pid: Some(0x0A55),
            manufacturer: Some("Northwind Audio".into()),
            product: Some("Studio USB Headset".into()),
            friendly_name: Some("Studio USB Headset".into()),
            serial_number: None,
            instance_id: r"USB\VID_1B1C&PID_0A55\SYNTH_3".into(),
            device_path: None,
            parent_instance_id: None,
            container_id: Some("{00000000-0000-4000-8000-00000000BB03}".into()),
            hardware_ids: vec![r"USB\VID_1B1C&PID_0A55".into()],
            driver: DriverInfo::default(),
            hid: None,
            audio: None,
            bluetooth: None,
            matched_profile: None,
            capabilities: CapabilityMap::new(),
        };

        let snap = RawDiscoverySnapshot {
            devices: vec![usb_kbd, usb_mouse, usb_headset],
            ..Default::default()
        };
        let candidates = correlate_candidates(&snap, "salt");
        assert_eq!(candidates.len(), 3);
        assert!(candidates.iter().any(|c| {
            c.public.category == DeviceCategory::Keyboard
                && c.public.device_role == DeviceRole::Peripheral
                && c.public.transport == PhysicalTransport::Usb
        }));
        assert!(candidates.iter().any(|c| {
            c.public.category == DeviceCategory::Mouse
                && c.public.device_role == DeviceRole::Peripheral
                && c.public.transport == PhysicalTransport::Usb
        }));
        assert!(candidates.iter().any(|c| {
            c.public.category == DeviceCategory::Headset
                && c.public.device_role == DeviceRole::Peripheral
                && c.public.transport == PhysicalTransport::Usb
        }));
    }
}
