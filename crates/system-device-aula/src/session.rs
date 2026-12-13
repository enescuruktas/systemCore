use crate::capability::{
    VerificationPolicy, resolve_capabilities, resolve_capabilities_with_context,
};
use crate::command::{AulaCommand, CommandOutcome, CommandRequest, validate_command};
use crate::error::{AulaError, AulaResult};
use crate::layout::valid_hardware_slots;
use crate::model::{
    AccessMode, AuditEntry, AulaCapabilityEntry, AulaChannelInfo, AulaDiagnosticsBundle,
    AulaModelVariant, AulaProfile, AulaSessionInfo, AulaStateSnapshot, ConnectionMode,
    ConnectionState, DeviceOverview, HardwareBackupRecord, HardwareIdentityStatus, KeyAction,
    KeyLayer, LightingEffect, ReactiveStreamMode, RgbColor, StateOrigin,
};
use crate::protocol::{
    AllowedOpcode, LED_BLOCK_LEN, MACRO_CHUNK_COUNT, MACRO_TABLE_LEN, MATRIX_LAYER_LEN,
    PER_KEY_BLOCK_LEN, PER_KEY_COMPACT_LEN, PER_KEY_PLANE_LEN, RGB_PALETTE_LEN,
    apply_custom_per_key_mode_to_led_block, apply_debounce_to_led_block, apply_keymap_layer,
    apply_lighting_to_led_block, apply_per_key_colors, apply_primary_color_to_palette,
    apply_side_light_to_led_block, apply_sleep_minutes_to_led_block, build_feature_frame,
    build_macro_chunk_request, build_plan_for_command, build_read_request,
    build_volatile_realtime_frame, check_led_write, check_matrix_write, check_per_key_write,
    check_rgb_write, extract_keymap_bindings, extract_per_key_colors, identify_model,
    led_signature_ok, macro_slot_map, matrix_signature_ok, parse_feature_response, parse_led_block,
    parse_macro_table, read_palette_color, rgb_signature_ok, side_color_index_to_rgb,
    upsert_macro_in_table,
};
use crate::reactive::{render_music_reactive_entries, render_telemetry_reactive_entries};
use crate::storage::ProfileStore;
use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};
use system_core::telemetry::current_utc_rfc3339;
use system_core::{
    BusType, Capability, CapabilityState, DeviceIdentity, HidTransport, SystemCoreError,
    TelemetryValue,
};
use system_discovery::{
    CpuLoadSampler, WasapiLoopbackCapture, WindowsHardwareDiscovery, discover_usb_topology,
};
use system_protocol::{format_hex, parse_hex_bytes};
use system_transport::WindowsHidTransport;
use tracing::{debug, info, warn};

const AULA_WIRED_VID: u16 = 0x258A;
const AULA_WIRED_PID: u16 = 0x010C;
const AULA_RF_VID: u16 = 0x3554;
const AULA_RF_PID: u16 = 0xFA09;
const MAX_AUDIT_ENTRIES: usize = 200;
/// Minimum delay between automatic (non-forced) identity verification attempts per connection.
const VERIFY_RETRY_INTERVAL: Duration = Duration::from_secs(10);

/// USB topology metadata extracted from device and configuration descriptors.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UsbDeviceMetadata {
    pub polling_interval_ms: Option<u8>,
    pub bcd_device: Option<u16>,
    pub manufacturer: Option<String>,
    pub product: Option<String>,
    pub serial_number: Option<String>,
}

/// Abstracts hardware discovery so `AulaService` is deterministically testable without OS hardware.
pub trait DiscoveryBackend: Send + Sync {
    fn discover_devices(&self) -> AulaResult<Vec<DeviceIdentity>>;
    fn query_usb_polling_interval_ms(&self, vid: u16, pid: u16) -> Option<u8>;

    fn query_usb_metadata(&self, vid: u16, pid: u16) -> UsbDeviceMetadata {
        UsbDeviceMetadata {
            polling_interval_ms: self.query_usb_polling_interval_ms(vid, pid),
            ..Default::default()
        }
    }
}

/// Default Windows discovery backend reusing `system-discovery`.
#[derive(Default)]
pub struct WindowsDiscoveryBackend {
    discovery: WindowsHardwareDiscovery,
}

impl WindowsDiscoveryBackend {
    pub fn new() -> Self {
        Self {
            discovery: WindowsHardwareDiscovery::new(),
        }
    }
}

fn is_candidate_vid_pid(vid: Option<u16>, pid: Option<u16>) -> bool {
    matches!(
        (vid, pid),
        (Some(AULA_WIRED_VID), Some(AULA_WIRED_PID)) | (Some(AULA_RF_VID), Some(AULA_RF_PID))
    )
}

fn non_empty_trimmed(val: Option<&str>) -> Option<String> {
    val.map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

impl DiscoveryBackend for WindowsDiscoveryBackend {
    fn discover_devices(&self) -> AulaResult<Vec<DeviceIdentity>> {
        let mut all = Vec::new();
        let mut bus_errors = Vec::new();

        for bus in [BusType::Usb, BusType::Hid] {
            match self.discovery.discover_bus(bus) {
                Ok(list) => {
                    for dev in list {
                        if is_candidate_vid_pid(dev.vid, dev.pid) {
                            all.push(dev);
                        }
                    }
                }
                Err(err) => bus_errors.push(err),
            }
        }

        if bus_errors.len() == 2 {
            return Err(AulaError::Core(bus_errors.remove(0)));
        }

        // Also check Bluetooth nodes whose display name explicitly references AULA F87.
        if let Ok(bt_list) = self.discovery.discover_bus(BusType::Bluetooth) {
            for dev in bt_list {
                let upper = dev.display_name().to_ascii_uppercase();
                if upper.contains("AULA F87") || upper.contains("AULA-F87") {
                    all.push(dev);
                }
            }
        }
        Ok(all)
    }

    fn query_usb_polling_interval_ms(&self, vid: u16, pid: u16) -> Option<u8> {
        self.query_usb_metadata(vid, pid).polling_interval_ms
    }

    fn query_usb_metadata(&self, vid: u16, pid: u16) -> UsbDeviceMetadata {
        let Ok(topo) = discover_usb_topology(Some(vid), Some(pid)) else {
            return UsbDeviceMetadata::default();
        };
        let Some(dev) = topo.devices.first() else {
            return UsbDeviceMetadata::default();
        };
        let polling_interval_ms = dev
            .configurations
            .iter()
            .flat_map(|cfg| cfg.interfaces.iter())
            .filter_map(|iface| iface.endpoints.first())
            .map(|ep| ep.interval)
            .find(|&interval| interval > 0);

        UsbDeviceMetadata {
            polling_interval_ms,
            bcd_device: Some(dev.device_descriptor.bcd_device),
            manufacturer: non_empty_trimmed(dev.manufacturer_string.as_deref()),
            product: non_empty_trimmed(dev.product_string.as_deref()),
            serial_number: non_empty_trimmed(dev.serial_number_string.as_deref()),
        }
    }
}

/// Abstracts opening HID transports in read-only vs read-write mode.
pub trait TransportFactory: Send + Sync {
    fn open_read_only(
        &self,
        device_path: &str,
        interface_number: Option<i32>,
    ) -> AulaResult<Box<dyn HidTransport>>;

    fn open_read_write(
        &self,
        device_path: &str,
        interface_number: Option<i32>,
    ) -> AulaResult<Box<dyn HidTransport>>;
}

/// Default Windows transport factory reusing `WindowsHidTransport`.
#[derive(Debug, Default)]
pub struct WindowsTransportFactory;

impl TransportFactory for WindowsTransportFactory {
    fn open_read_only(
        &self,
        device_path: &str,
        interface_number: Option<i32>,
    ) -> AulaResult<Box<dyn HidTransport>> {
        let transport = WindowsHidTransport::open_read_only(device_path, interface_number)?;
        Ok(Box::new(transport))
    }

    fn open_read_write(
        &self,
        device_path: &str,
        interface_number: Option<i32>,
    ) -> AulaResult<Box<dyn HidTransport>> {
        let transport = WindowsHidTransport::open(device_path, interface_number)?;
        if !transport.can_write() {
            return Err(AulaError::AccessDenied(
                "Windows denied write access (GENERIC_WRITE) on vendor HID channel".to_string(),
            ));
        }
        Ok(Box::new(transport))
    }
}

/// Correlated AULA candidate hardware channels resolved from discovery output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocatedAulaDevice {
    pub mode: ConnectionMode,
    pub vid_pid: String,
    pub manufacturer: Option<String>,
    pub product: Option<String>,
    pub serial_number: Option<String>,
    pub container_id: Option<String>,
    pub channels: Vec<AulaChannelInfo>,
    pub col05_path: Option<String>,
    pub col06_path: Option<String>,
    pub bluetooth_battery_percent: Option<TelemetryValue<u8>>,
}

/// Narrow physical target filter passed by `system-app` so `AulaService` binds strictly
/// to the user-selected wired physical keyboard and never collides with paired Bluetooth
/// or 2.4 GHz entries of the same keyboard model.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WiredTargetScope {
    pub container_id: Option<String>,
    pub device_paths: Vec<String>,
}

fn normalize_guid_str(raw: &str) -> String {
    raw.trim().trim_matches(['{', '}']).to_ascii_lowercase()
}

/// Correlates discovered PnP/USB/HID/Bluetooth entries into a single candidate AULA device.
pub fn locate_aula_channels(devices: &[DeviceIdentity]) -> AulaResult<Option<LocatedAulaDevice>> {
    locate_aula_channels_scoped(devices, None)
}

/// Correlates discovered entries into a single candidate AULA device, optionally scoped to
/// an exact user-selected wired `container_id` / `device_paths` so coexisting Bluetooth or
/// 2.4 GHz entries never cause a false `AmbiguousDevice` error.
pub fn locate_aula_channels_scoped(
    devices: &[DeviceIdentity],
    scope: Option<&WiredTargetScope>,
) -> AulaResult<Option<LocatedAulaDevice>> {
    let candidates: Vec<&DeviceIdentity> = if let Some(s) = scope {
        let norm_scope_cid = s.container_id.as_deref().map(normalize_guid_str);
        let lower_paths: Vec<String> = s
            .device_paths
            .iter()
            .map(|p| p.to_ascii_lowercase())
            .collect();
        devices
            .iter()
            .filter(|d| {
                if d.vid != Some(AULA_WIRED_VID) || d.pid != Some(AULA_WIRED_PID) {
                    return false;
                }
                let cid_match = norm_scope_cid.as_deref().is_some_and(|sc| {
                    d.container_id
                        .as_deref()
                        .is_some_and(|dc| normalize_guid_str(dc) == sc)
                });
                let path_match = !lower_paths.is_empty()
                    && d.device_path
                        .as_deref()
                        .is_some_and(|dp| lower_paths.contains(&dp.to_ascii_lowercase()));
                if norm_scope_cid.is_some() || !lower_paths.is_empty() {
                    cid_match || path_match
                } else {
                    true
                }
            })
            .collect()
    } else {
        let all: Vec<&DeviceIdentity> = devices
            .iter()
            .filter(|d| {
                let is_wired = d.vid == Some(AULA_WIRED_VID) && d.pid == Some(AULA_WIRED_PID);
                let is_rf = d.vid == Some(AULA_RF_VID) && d.pid == Some(AULA_RF_PID);
                let is_bt = d.bus_type == BusType::Bluetooth && {
                    let name = d.display_name().to_ascii_uppercase();
                    name.contains("AULA F87") || name.contains("AULA-F87")
                };
                is_wired || is_rf || is_bt
            })
            .collect();
        // If a USB wired AULA keyboard is present alongside a paired Bluetooth/RF entry of the
        // same keyboard, prioritize the USB wired transport rather than falsely failing as ambiguous.
        let wired_only: Vec<&DeviceIdentity> = all
            .iter()
            .copied()
            .filter(|d| d.vid == Some(AULA_WIRED_VID) && d.pid == Some(AULA_WIRED_PID))
            .collect();
        if !wired_only.is_empty() {
            wired_only
        } else {
            all
        }
    };

    if candidates.is_empty() {
        return Ok(None);
    }

    // Group by container_id (fallback to VID:PID) to detect multiple physical keyboards.
    let mut groups: BTreeMap<String, Vec<&DeviceIdentity>> = BTreeMap::new();
    for dev in candidates {
        let key = dev.container_id.clone().unwrap_or_else(|| {
            dev.vid_pid()
                .map(|vp| vp.to_string())
                .unwrap_or_else(|| dev.instance_id.clone())
        });
        groups.entry(key).or_default().push(dev);
    }

    if groups.len() > 1 {
        return Err(AulaError::AmbiguousDevice(format!(
            "Found {} distinct candidate groups ({}); disconnect extra keyboards or target one device",
            groups.len(),
            groups.keys().cloned().collect::<Vec<_>>().join(", ")
        )));
    }

    let Some((_, group)) = groups.into_iter().next() else {
        return Ok(None);
    };

    let primary = group.first().copied().ok_or_else(|| {
        AulaError::DeviceNotFound("Empty topology group for AULA candidate".to_string())
    })?;

    let mode = if group
        .iter()
        .any(|d| d.vid == Some(AULA_WIRED_VID) && d.pid == Some(AULA_WIRED_PID))
    {
        ConnectionMode::UsbWired
    } else if group
        .iter()
        .any(|d| d.vid == Some(AULA_RF_VID) && d.pid == Some(AULA_RF_PID))
    {
        ConnectionMode::Rf24Ghz
    } else {
        ConnectionMode::Bluetooth
    };

    let vid_pid = group
        .iter()
        .find_map(|d| d.vid_pid().map(|vp| vp.to_string()))
        .unwrap_or_else(|| "unknown".to_string());
    let manufacturer = group
        .iter()
        .filter(|d| d.bus_type == BusType::Hid)
        .find_map(|d| non_empty_trimmed(d.manufacturer.as_deref()))
        .or_else(|| {
            group
                .iter()
                .find_map(|d| non_empty_trimmed(d.manufacturer.as_deref()))
        });
    let product = group
        .iter()
        .filter(|d| d.bus_type == BusType::Hid)
        .find_map(|d| non_empty_trimmed(d.product.as_deref()))
        .or_else(|| {
            group
                .iter()
                .find_map(|d| non_empty_trimmed(d.product.as_deref()))
        });
    let serial_number = group
        .iter()
        .filter(|d| d.bus_type == BusType::Hid)
        .find_map(|d| non_empty_trimmed(d.serial_number.as_deref()))
        .or_else(|| {
            group
                .iter()
                .find_map(|d| non_empty_trimmed(d.serial_number.as_deref()))
        });
    let container_id = primary.container_id.clone();
    let bluetooth_battery_percent = group
        .iter()
        .find_map(|d| d.bluetooth.as_ref().map(|bt| bt.battery_percent.clone()));

    let mut channels = Vec::new();
    let mut col05_path = None;
    let mut col06_path = None;

    for dev in &group {
        if dev.bus_type != BusType::Hid {
            continue;
        }
        let Some(hid) = &dev.hid else {
            continue;
        };
        let Some(path) = &dev.device_path else {
            continue;
        };

        let tag = derive_collection_tag(&dev.instance_id, hid.interface_number, hid);
        let access_state = dev.capabilities.get(&Capability::HidFeatureReport);

        if hid.interface_number == Some(1) && hid.usage_page == 0xFF00 && hid.usage == 0x0001 {
            if hid.feature_report_byte_length == 6 {
                col05_path = Some(path.clone());
            } else if hid.feature_report_byte_length == 520 {
                col06_path = Some(path.clone());
            }
        }

        channels.push(AulaChannelInfo {
            collection_tag: tag,
            device_path: path.clone(),
            interface_number: hid.interface_number,
            usage_page: hid.usage_page,
            usage: hid.usage,
            input_bytes: hid.input_report_byte_length,
            output_bytes: hid.output_report_byte_length,
            feature_bytes: hid.feature_report_byte_length,
            access_state,
        });
    }

    Ok(Some(LocatedAulaDevice {
        mode,
        vid_pid,
        manufacturer,
        product,
        serial_number,
        container_id,
        channels,
        col05_path,
        col06_path,
        bluetooth_battery_percent,
    }))
}

fn derive_collection_tag(
    instance_id: &str,
    mi: Option<i32>,
    hid: &system_core::HidInterfaceInfo,
) -> String {
    let upper = instance_id.to_ascii_uppercase();
    if let Some(col_pos) = upper.find("COL") {
        let tail = &upper[col_pos..];
        let col_part: String = tail.chars().take(5).collect();
        if let Some(m) = mi {
            return format!("MI_{m:02}&{col_part}");
        }
        return col_part;
    }
    if let Some(m) = mi {
        return format!("MI_{m:02} (0x{:04X}:0x{:04X})", hid.usage_page, hid.usage);
    }
    format!("HID (0x{:04X}:0x{:04X})", hid.usage_page, hid.usage)
}

struct SessionState {
    read_only_mode: bool,
    verification_policy: VerificationPolicy,
    identity_status: HardwareIdentityStatus,
    last_identity_fingerprint: Option<[u8; 6]>,
    last_bcd_device: Option<u16>,
    located: Option<LocatedAulaDevice>,
    overview: DeviceOverview,
    capabilities: Vec<AulaCapabilityEntry>,
    active_profile: AulaProfile,
    last_verified_backup_id: Option<String>,
    audit_log: VecDeque<AuditEntry>,
    cancel_flag: Arc<AtomicBool>,
    revision: u64,
    initialized: bool,
    session: Option<AulaSessionInfo>,
    next_session_id: u64,
    last_verify_attempt: Option<Instant>,
}

/// Everything read (read-only) from a verified F87 Pro to populate the UI with real values.
struct HardwarePages {
    variant: AulaModelVariant,
    fingerprint: [u8; 6],
    led: [u8; LED_BLOCK_LEN],
    rgb: [u8; RGB_PALETTE_LEN],
    layer0: [u8; MATRIX_LAYER_LEN],
    layer1: [u8; MATRIX_LAYER_LEN],
    per_key: Option<Vec<u8>>,
}

struct ReactiveWorker {
    stop: Arc<AtomicBool>,
    handle: Option<thread::JoinHandle<()>>,
}

/// Thread-safe, serialized controller service for AULA F87 / F87 Pro keyboards.
pub struct AulaService {
    discovery: Arc<dyn DiscoveryBackend>,
    transport_factory: Arc<dyn TransportFactory>,
    store: ProfileStore,
    io_delays_enabled: bool,
    auto_verify: Arc<AtomicBool>,
    target_scope: Mutex<Option<WiredTargetScope>>,
    cancel_flag: Arc<AtomicBool>,
    reactive_mode_code: Arc<AtomicU8>,
    reactive_worker: Mutex<Option<ReactiveWorker>>,
    /// Serializes discovery passes so a stale discovery result can never overwrite a newer one.
    refresh_gate: Mutex<()>,
    state: Mutex<SessionState>,
}

impl Drop for AulaService {
    fn drop(&mut self) {
        self.stop_reactive_worker();
    }
}

impl AulaService {
    /// Creates a production Windows service instance in read-only, hardware-verified mode.
    ///
    /// Production instances automatically verify the `0x82` identity (read-only) on connect.
    pub fn new_windows() -> Self {
        Self::with_backends(
            Arc::new(WindowsDiscoveryBackend::new()),
            Arc::new(WindowsTransportFactory),
            ProfileStore::default_user_store(),
            VerificationPolicy::StrictHardwareVerified,
        )
        .with_auto_verify(true)
    }

    /// Creates a service with custom backends and verification policy (used by tests).
    pub fn with_backends(
        discovery: Arc<dyn DiscoveryBackend>,
        transport_factory: Arc<dyn TransportFactory>,
        store: ProfileStore,
        verification_policy: VerificationPolicy,
    ) -> Self {
        let identity_status = HardwareIdentityStatus::UnverifiedCandidate {
            reason: "Not yet discovered".to_string(),
        };
        let capabilities = resolve_capabilities(
            ConnectionMode::Disconnected,
            &[],
            &identity_status,
            &verification_policy,
        );
        let overview = empty_overview(ConnectionState::Disconnected, identity_status.clone());
        let active_profile = store
            .list_profiles()
            .ok()
            .and_then(|mut v| v.drain(..).next())
            .unwrap_or_else(ProfileStore::default_template_profile);

        let cancel_flag = Arc::new(AtomicBool::new(false));
        Self {
            discovery,
            transport_factory,
            store,
            io_delays_enabled: true,
            auto_verify: Arc::new(AtomicBool::new(false)),
            target_scope: Mutex::new(None),
            cancel_flag: Arc::clone(&cancel_flag),
            reactive_mode_code: Arc::new(AtomicU8::new(0)),
            reactive_worker: Mutex::new(None),
            refresh_gate: Mutex::new(()),
            state: Mutex::new(SessionState {
                read_only_mode: true,
                verification_policy,
                identity_status,
                last_identity_fingerprint: None,
                last_bcd_device: None,
                located: None,
                overview,
                capabilities,
                active_profile,
                last_verified_backup_id: None,
                audit_log: VecDeque::with_capacity(MAX_AUDIT_ENTRIES),
                cancel_flag,
                revision: 0,
                initialized: false,
                session: None,
                next_session_id: 1,
                last_verify_attempt: None,
            }),
        }
    }

    /// Enables automatic read-only `0x82` identity verification and live state hydration whenever
    /// a keyboard connects. Never writes to hardware.
    pub fn with_auto_verify(self, enabled: bool) -> Self {
        self.auto_verify.store(enabled, Ordering::Release);
        self
    }

    /// Updates automatic `0x82` verification at runtime (used by `system-app` to keep passive
    /// discovery strictly zero-transfer until a target is explicitly selected).
    pub fn set_auto_verify_enabled(&self, enabled: bool) {
        self.auto_verify.store(enabled, Ordering::Release);
    }

    /// Binds `AulaService` to a specific user-selected physical wired keyboard (`container_id` /
    /// `device_paths`) so coexisting Bluetooth/2.4 GHz entries never cause `AmbiguousDevice`.
    pub fn set_target_scope(&self, scope: Option<WiredTargetScope>) {
        if let Ok(mut guard) = self.target_scope.lock() {
            *guard = scope;
        }
    }

    fn current_reactive_mode(&self) -> ReactiveStreamMode {
        match self.reactive_mode_code.load(Ordering::Acquire) {
            1 => ReactiveStreamMode::Music,
            2 => ReactiveStreamMode::Telemetry,
            _ => ReactiveStreamMode::Off,
        }
    }

    fn reactive_mode_to_code(mode: ReactiveStreamMode) -> u8 {
        match mode {
            ReactiveStreamMode::Off => 0,
            ReactiveStreamMode::Music => 1,
            ReactiveStreamMode::Telemetry => 2,
        }
    }

    fn stop_reactive_worker(&self) {
        let taken = self.reactive_worker.lock().ok().and_then(|mut w| w.take());
        if let Some(mut worker) = taken {
            worker.stop.store(true, Ordering::Relaxed);
            if let Some(handle) = worker.handle.take() {
                let _ = handle.join();
            }
        }
        self.reactive_mode_code.store(0, Ordering::Release);
    }

    /// Disables or enables inter-frame HID protocol delays (useful for fast deterministic unit tests).
    pub fn with_io_delays(mut self, enabled: bool) -> Self {
        self.io_delays_enabled = enabled;
        self
    }

    pub fn store(&self) -> &ProfileStore {
        &self.store
    }

    pub fn snapshot(&self) -> AulaResult<AulaStateSnapshot> {
        let guard = self
            .state
            .lock()
            .map_err(|_| AulaError::TransportBusy("Session state mutex poisoned".to_string()))?;
        Ok(build_snapshot(&guard, self.current_reactive_mode()))
    }

    /// Explicitly toggles read-only safety lock. Disables write operations immediately when `true`.
    pub fn set_read_only_mode(&self, read_only: bool) -> AulaResult<AulaStateSnapshot> {
        if read_only {
            self.stop_reactive_worker();
        }
        let mut guard = self
            .state
            .lock()
            .map_err(|_| AulaError::TransportBusy("Session state mutex poisoned".to_string()))?;
        guard.read_only_mode = read_only;
        guard.revision += 1;
        if guard.located.is_some() {
            guard.overview.connection_state = if read_only {
                ConnectionState::ConnectedReadOnly
            } else {
                ConnectionState::ConnectedWritable
            };
        }
        push_audit(
            &mut guard.audit_log,
            "set_read_only_mode",
            false,
            "ok",
            format!("read_only_mode={read_only}"),
        );
        Ok(build_snapshot(&guard, self.current_reactive_mode()))
    }

    /// Cancels any in-flight cooperative operation and stops reactive streaming without
    /// blocking on the session state mutex.
    pub fn cancel_active(&self) -> AulaResult<()> {
        self.cancel_flag.store(true, Ordering::SeqCst);
        self.stop_reactive_worker();
        Ok(())
    }

    /// Performs strictly read-only device discovery, channel mapping, capability resolution and
    /// (when enabled) automatic `0x82` identity verification. Explicit/forced pass: always retries
    /// verification of an unverified keyboard.
    pub fn refresh(&self) -> AulaResult<AulaStateSnapshot> {
        self.refresh_inner(true)
    }

    /// Background discovery pass used by the hotplug watcher. Identical to [`Self::refresh`] except
    /// that failed automatic verification attempts are rate-limited per connection.
    pub fn poll(&self) -> AulaResult<AulaStateSnapshot> {
        self.refresh_inner(false)
    }

    fn invalidate_session(&self, guard: &mut SessionState, reason: &str) {
        self.stop_reactive_worker();
        let had_session = guard.session.take().is_some();
        guard.read_only_mode = true;
        guard.located = None;
        guard.last_identity_fingerprint = None;
        guard.last_bcd_device = None;
        guard.last_verify_attempt = None;
        guard.last_verified_backup_id = None;
        let id_status = HardwareIdentityStatus::UnverifiedCandidate {
            reason: reason.to_string(),
        };
        guard.identity_status = id_status.clone();
        guard.capabilities = resolve_capabilities(
            ConnectionMode::Disconnected,
            &[],
            &id_status,
            &guard.verification_policy,
        );
        guard.overview = empty_overview(ConnectionState::Disconnected, id_status);
        if had_session {
            push_audit(
                &mut guard.audit_log,
                "session_ended",
                false,
                "ok",
                format!("Hardware session invalidated: {reason}"),
            );
        }
    }

    fn refresh_inner(&self, force_verify: bool) -> AulaResult<AulaStateSnapshot> {
        let _gate = self
            .refresh_gate
            .lock()
            .map_err(|_| AulaError::TransportBusy("Refresh gate mutex poisoned".to_string()))?;

        let devices = match self.discovery.discover_devices() {
            Ok(devices) => devices,
            Err(err) => {
                let mut guard = self.state.lock().map_err(|_| {
                    AulaError::TransportBusy("Session state mutex poisoned".to_string())
                })?;
                self.invalidate_session(&mut guard, "Hardware discovery failed");
                guard.overview.connection_state = ConnectionState::Faulted;
                guard.initialized = true;
                guard.revision += 1;
                push_audit(
                    &mut guard.audit_log,
                    "refresh",
                    false,
                    "error",
                    err.to_string(),
                );
                return Err(err);
            }
        };
        let scope = self.target_scope.lock().ok().and_then(|g| g.clone());
        let located_res = locate_aula_channels_scoped(&devices, scope.as_ref());

        let mut guard = self
            .state
            .lock()
            .map_err(|_| AulaError::TransportBusy("Session state mutex poisoned".to_string()))?;

        match located_res {
            Ok(Some(loc)) => {
                let usb_meta = match loc.mode {
                    ConnectionMode::UsbWired => self
                        .discovery
                        .query_usb_metadata(AULA_WIRED_VID, AULA_WIRED_PID),
                    ConnectionMode::Rf24Ghz => {
                        self.discovery.query_usb_metadata(AULA_RF_VID, AULA_RF_PID)
                    }
                    ConnectionMode::Bluetooth | ConnectionMode::Disconnected => {
                        UsbDeviceMetadata::default()
                    }
                };

                let manufacturer = usb_meta
                    .manufacturer
                    .clone()
                    .or_else(|| loc.manufacturer.clone());
                let product = usb_meta.product.clone().or_else(|| loc.product.clone());
                let serial_number = usb_meta
                    .serial_number
                    .clone()
                    .or_else(|| loc.serial_number.clone());

                let polling_rate_hz = match loc.mode {
                    ConnectionMode::UsbWired => match usb_meta.polling_interval_ms {
                        Some(interval) if interval > 0 => {
                            let hz = (1000u16 / u16::from(interval)).max(1);
                            TelemetryValue::estimated(
                                hz,
                                format!(
                                    "Nominal host schedule from USB endpoint descriptor bInterval={interval} ms (not independently measured effective keyboard polling rate)"
                                ),
                            )
                        }
                        _ => TelemetryValue::unavailable(
                            "USB endpoint bInterval not reported in current session",
                        ),
                    },
                    ConnectionMode::Rf24Ghz => TelemetryValue::unavailable(
                        "2.4 GHz dongle endpoint interval not verified locally",
                    ),
                    ConnectionMode::Bluetooth => {
                        TelemetryValue::unavailable("Bluetooth link polling varies by host stack")
                    }
                    ConnectionMode::Disconnected => {
                        TelemetryValue::unavailable("Keyboard disconnected")
                    }
                };

                let same_device = guard.located.as_ref().is_some_and(|prev| {
                    prev.vid_pid == loc.vid_pid
                        && prev.container_id == loc.container_id
                        && prev.mode == loc.mode
                        && prev.col06_path == loc.col06_path
                });
                if !same_device && guard.located.is_some() {
                    // Device replaced or re-enumerated: nothing verified for the old device may carry over.
                    self.stop_reactive_worker();
                    guard.read_only_mode = true;
                    guard.last_verified_backup_id = None;
                }
                let identity_status = if guard.verification_policy
                    != VerificationPolicy::StrictHardwareVerified
                    || (same_device
                        && matches!(
                            guard.identity_status,
                            HardwareIdentityStatus::Verified { .. }
                        )) {
                    guard.identity_status.clone()
                } else {
                    HardwareIdentityStatus::UnverifiedCandidate {
                        reason: format!(
                            "Candidate {} detected ({}); 0x82 hardware fingerprint not read yet",
                            loc.vid_pid,
                            product.as_deref().unwrap_or("Unknown Product")
                        ),
                    }
                };

                let capabilities = resolve_capabilities_with_context(
                    loc.mode,
                    &loc.channels,
                    &identity_status,
                    Some(loc.vid_pid.as_str()),
                    usb_meta.bcd_device,
                    &guard.verification_policy,
                );

                let battery_percent = loc.bluetooth_battery_percent.clone().unwrap_or_else(|| {
                    TelemetryValue::unavailable(
                        "Battery telemetry not exposed in current mode / protocol unverified",
                    )
                });

                let conn_state = if guard.read_only_mode {
                    ConnectionState::ConnectedReadOnly
                } else {
                    ConnectionState::ConnectedWritable
                };

                let any_access_denied = loc
                    .channels
                    .iter()
                    .any(|c| matches!(c.access_state, CapabilityState::AccessDenied { .. }));
                let official_software_warning = if any_access_denied {
                    Some(
                        "Windows denied access on a vendor HID collection. Close the official AULA driver if running."
                            .to_string(),
                    )
                } else {
                    Some(
                        "Close the official AULA software before sending configuration writes to avoid HID race conditions."
                            .to_string(),
                    )
                };

                let same_fingerprint = if same_device
                    && matches!(identity_status, HardwareIdentityStatus::Verified { .. })
                {
                    guard.last_identity_fingerprint
                } else {
                    None
                };

                let firmware_note = format_firmware_note(usb_meta.bcd_device, same_fingerprint);

                guard.overview = DeviceOverview {
                    connection_state: conn_state,
                    connection_mode: loc.mode,
                    identity_status: identity_status.clone(),
                    vid_pid: Some(loc.vid_pid.clone()),
                    manufacturer,
                    product,
                    serial_number,
                    container_id: loc.container_id.clone(),
                    polling_rate_hz,
                    firmware_version: TelemetryValue::unavailable(firmware_note),
                    battery_percent,
                    battery_charging: TelemetryValue::unavailable(
                        "Charging status not exposed in current mode",
                    ),
                    channels: loc.channels.clone(),
                    official_software_warning,
                };
                guard.last_identity_fingerprint = same_fingerprint;
                guard.last_bcd_device = usb_meta.bcd_device;
                guard.identity_status = identity_status;
                guard.capabilities = capabilities;
                let vid_pid_for_audit = loc.vid_pid.clone();
                guard.located = Some(loc);

                if !same_device {
                    let session_id = guard.next_session_id;
                    guard.next_session_id += 1;
                    guard.session = Some(AulaSessionInfo {
                        session_id,
                        started_at_utc: current_utc_rfc3339(),
                        verified_at_utc: None,
                        identity_fingerprint: None,
                    });
                    guard.last_verify_attempt = None;
                    push_audit(
                        &mut guard.audit_log,
                        "device_connected",
                        false,
                        "ok",
                        format!("Session {session_id}: detected {vid_pid_for_audit}"),
                    );
                }

                self.maybe_auto_verify(&mut guard, force_verify);
                debug!("Refreshed AULA discovery state");
            }
            Ok(None) => {
                self.invalidate_session(&mut guard, "No connected AULA candidate device found");
            }
            Err(err) => {
                self.invalidate_session(&mut guard, "AULA channel mapping failed");
                guard.overview.connection_state = ConnectionState::Faulted;
                push_audit(
                    &mut guard.audit_log,
                    "refresh",
                    false,
                    "error",
                    err.to_string(),
                );
                guard.initialized = true;
                guard.revision += 1;
                return Err(err);
            }
        }

        guard.initialized = true;
        guard.revision += 1;
        Ok(build_snapshot(&guard, self.current_reactive_mode()))
    }

    /// Read-only automatic identity verification: reads the `0x82` fingerprint and, on a verified
    /// F87 Pro, the live configuration blocks. Never writes, never saves flash, never bypasses
    /// capability gates (capabilities are re-resolved from the real fingerprint).
    fn maybe_auto_verify(&self, guard: &mut SessionState, force: bool) {
        if !self.auto_verify.load(Ordering::Acquire)
            || guard.verification_policy != VerificationPolicy::StrictHardwareVerified
            || matches!(
                guard.identity_status,
                HardwareIdentityStatus::Verified { .. }
            )
        {
            return;
        }
        let Some(located) = guard.located.clone() else {
            return;
        };
        if located.mode != ConnectionMode::UsbWired || located.col06_path.is_none() {
            return;
        }
        if !force
            && guard
                .last_verify_attempt
                .is_some_and(|at| at.elapsed() < VERIFY_RETRY_INTERVAL)
        {
            return;
        }
        guard.last_verify_attempt = Some(Instant::now());
        guard.cancel_flag.store(false, Ordering::Relaxed);
        let cancel = Arc::clone(&guard.cancel_flag);

        let result = self
            .open_col06_rw(&located)
            .and_then(|mut transport| self.read_hardware_pages(&mut *transport, &cancel));
        match result {
            Ok(pages) => match self.apply_verified_pages(guard, &located, &pages) {
                Ok(()) => {
                    info!(variant = ?pages.variant, "Automatically verified keyboard identity (read-only)");
                    push_audit(
                        &mut guard.audit_log,
                        "auto_verify_identity",
                        false,
                        "ok",
                        format!(
                            "Verified {:?} via 0x82 [{}]; hydrated live hardware state (read-only, no flash writes)",
                            pages.variant,
                            format_hex(&pages.fingerprint)
                        ),
                    );
                }
                Err(err) => self.record_verify_failure(guard, &located, &err),
            },
            Err(err) => self.record_verify_failure(guard, &located, &err),
        }
    }

    fn record_verify_failure(
        &self,
        guard: &mut SessionState,
        located: &LocatedAulaDevice,
        err: &AulaError,
    ) {
        let reason = format!(
            "Candidate {} detected; automatic 0x82 identity verification failed: {err}",
            located.vid_pid
        );
        let previously_reported = matches!(
            &guard.identity_status,
            HardwareIdentityStatus::UnverifiedCandidate { reason: prev } if *prev == reason
        );
        let id_status = HardwareIdentityStatus::UnverifiedCandidate { reason };
        guard.identity_status = id_status.clone();
        guard.overview.identity_status = id_status.clone();
        guard.capabilities = resolve_capabilities_with_context(
            located.mode,
            &located.channels,
            &id_status,
            Some(located.vid_pid.as_str()),
            guard.last_bcd_device,
            &guard.verification_policy,
        );
        warn!(error = %err, "Automatic keyboard identity verification failed");
        if !previously_reported {
            push_audit(
                &mut guard.audit_log,
                "auto_verify_identity",
                false,
                "error",
                err.to_string(),
            );
        }
    }

    /// Read-only HID reads of identity + live configuration (no backup, no flash writes).
    fn read_hardware_pages(
        &self,
        transport: &mut dyn HidTransport,
        cancel: &AtomicBool,
    ) -> AulaResult<HardwarePages> {
        let (variant, fingerprint) =
            self.read_verified_identity_with_fingerprint(transport, cancel)?;
        if variant != AulaModelVariant::F87Pro {
            return Err(AulaError::UnsupportedInCurrentMode(format!(
                "Connected keyboard identified as {variant:?} via 0x82 [{}]; live configuration reads and writes require the F87 Pro fingerprint",
                format_hex(&fingerprint)
            )));
        }
        let led = self.read_verified_led(transport, cancel)?;
        let rgb = self.read_verified_rgb(transport, cancel)?;
        let layer0 = self.read_verified_matrix(transport, 0, cancel)?;
        let layer1 = self.read_verified_matrix(transport, 1, cancel)?;
        let per_key = match self.read_per_key_block(transport, cancel) {
            Ok(bytes) => Some(bytes),
            Err(
                err @ (AulaError::Disconnected(_)
                | AulaError::AccessDenied(_)
                | AulaError::Cancelled(_)),
            ) => return Err(err),
            Err(err) => {
                warn!(error = %err, "Per-key block read failed; per-key colors not hydrated");
                None
            }
        };
        Ok(HardwarePages {
            variant,
            fingerprint,
            led,
            rgb,
            layer0,
            layer1,
            per_key,
        })
    }

    /// Commits a successful readback: hydrates the profile from real values and re-resolves every
    /// capability from the genuinely read identity (never hardcoded).
    fn apply_verified_pages(
        &self,
        guard: &mut SessionState,
        located: &LocatedAulaDevice,
        pages: &HardwarePages,
    ) -> AulaResult<()> {
        Self::hydrate_profile_from_hardware(
            guard,
            &pages.led,
            &pages.rgb,
            &pages.layer0,
            &pages.layer1,
            pages.per_key.as_deref(),
        )?;
        let id_status = HardwareIdentityStatus::Verified {
            variant: pages.variant,
            firmware_version: None,
        };
        guard.last_identity_fingerprint = Some(pages.fingerprint);
        guard.overview.firmware_version = TelemetryValue::unavailable(format_firmware_note(
            guard.last_bcd_device,
            Some(pages.fingerprint),
        ));
        guard.identity_status = id_status.clone();
        guard.overview.identity_status = id_status.clone();
        guard.capabilities = resolve_capabilities_with_context(
            located.mode,
            &located.channels,
            &id_status,
            Some(located.vid_pid.as_str()),
            guard.last_bcd_device,
            &guard.verification_policy,
        );
        if let Some(session) = guard.session.as_mut() {
            session.verified_at_utc = Some(current_utc_rfc3339());
            session.identity_fingerprint = Some(format_hex(&pages.fingerprint));
        }
        Ok(())
    }

    /// Executes a typed, validated command through capability, safety, dry-run, and transport gates.
    pub fn execute(&self, req: CommandRequest) -> AulaResult<CommandOutcome> {
        let result = self.execute_inner(req);
        if let Ok(mut guard) = self.state.lock() {
            guard.revision += 1;
        }
        result
    }

    fn execute_inner(&self, req: CommandRequest) -> AulaResult<CommandOutcome> {
        validate_command(&req.command)?;

        if !req.dry_run && !matches!(req.command, AulaCommand::RefreshDevice) {
            self.stop_reactive_worker();
        }

        if matches!(req.command, AulaCommand::RefreshDevice) {
            if req.dry_run {
                let guard = self.state.lock().map_err(|_| {
                    AulaError::TransportBusy("Session state mutex poisoned".to_string())
                })?;
                return Ok(CommandOutcome {
                    executed: false,
                    dry_run: true,
                    state_origin: guard.active_profile.state_origin,
                    message: "Dry-run validated RefreshDevice; zero hardware discovery or HID transfers executed".to_string(),
                    planned_transfers: Vec::new(),
                    flash_write_skipped_unchanged: false,
                });
            }
            let _ = self.refresh()?;
            let guard = self.state.lock().map_err(|_| {
                AulaError::TransportBusy("Session state mutex poisoned".to_string())
            })?;
            return Ok(CommandOutcome {
                executed: true,
                dry_run: false,
                state_origin: guard.active_profile.state_origin,
                message: "Hardware discovery refreshed (read-only)".to_string(),
                planned_transfers: Vec::new(),
                flash_write_skipped_unchanged: false,
            });
        }

        let mut guard = self
            .state
            .lock()
            .map_err(|_| AulaError::TransportBusy("Session state mutex poisoned".to_string()))?;
        guard.cancel_flag.store(false, Ordering::Relaxed);

        let located = guard.located.clone().ok_or_else(|| {
            AulaError::DeviceNotFound("Connect and refresh an AULA keyboard first".to_string())
        })?;

        for req_cap in req.command.required_capabilities() {
            let cap_entry = guard
                .capabilities
                .iter()
                .find(|c| c.id == req_cap)
                .cloned()
                .ok_or_else(|| AulaError::CapabilityNotVerified {
                    capability: format!("{req_cap:?}"),
                    reason: "Capability entry missing".to_string(),
                })?;

            match &cap_entry.state {
                CapabilityState::Supported { .. } => {}
                CapabilityState::AccessDenied { reason } => {
                    return Err(AulaError::AccessDenied(reason.clone()));
                }
                CapabilityState::Unsupported { reason } => {
                    return Err(AulaError::UnsupportedInCurrentMode(reason.clone()));
                }
                CapabilityState::Unknown { reason } => {
                    return Err(AulaError::CapabilityNotVerified {
                        capability: cap_entry.name,
                        reason: reason.clone(),
                    });
                }
            }
        }

        if let AulaCommand::RestoreVerifiedBackup { backup_id } = &req.command {
            let _backup = self.store.load_verified_backup(backup_id)?;
        }

        let access = req.command.access_mode();
        if access != AccessMode::ReadOnly && guard.read_only_mode && !req.dry_run {
            return Err(AulaError::ReadOnlySession(req.command.name().to_string()));
        }
        if access == AccessMode::PersistentWrite && !req.confirm_persistent_write && !req.dry_run {
            return Err(AulaError::WriteAuthorizationRequired(
                req.command.name().to_string(),
            ));
        }

        let steps = build_plan_for_command(&req.command)?;

        if req.dry_run {
            push_audit(
                &mut guard.audit_log,
                req.command.name(),
                true,
                "dry_run",
                format!("Validated {} transfer step(s)", steps.len()),
            );
            return Ok(CommandOutcome {
                executed: false,
                dry_run: true,
                state_origin: guard.active_profile.state_origin,
                message: format!(
                    "Dry-run validated {} transfer step(s); zero bytes sent to hardware",
                    steps.len()
                ),
                planned_transfers: steps,
                flash_write_skipped_unchanged: false,
            });
        }

        if matches!(
            req.command,
            AulaCommand::SetReactiveMode(ReactiveStreamMode::Off)
        ) {
            push_audit(
                &mut guard.audit_log,
                req.command.name(),
                false,
                "ok",
                "Stopped volatile 0x08 reactive streaming",
            );
            return Ok(CommandOutcome {
                executed: true,
                dry_run: false,
                state_origin: guard.active_profile.state_origin,
                message: "Stopped volatile 0x08 reactive lighting stream".to_string(),
                planned_transfers: Vec::new(),
                flash_write_skipped_unchanged: false,
            });
        }

        let cancel_flag = Arc::clone(&guard.cancel_flag);
        let outcome =
            match self.execute_f87pro_command(&mut guard, &located, &req.command, &cancel_flag) {
                Ok(outcome) => outcome,
                Err(err) => {
                    if matches!(err, AulaError::Disconnected(_)) {
                        self.invalidate_session(
                            &mut guard,
                            "Keyboard disconnected during operation",
                        );
                    } else if matches!(err, AulaError::AccessDenied(_)) {
                        guard.overview.connection_state = ConnectionState::Faulted;
                    }
                    push_audit(
                        &mut guard.audit_log,
                        req.command.name(),
                        false,
                        "error",
                        err.to_string(),
                    );
                    return Err(err);
                }
            };

        push_audit(
            &mut guard.audit_log,
            req.command.name(),
            false,
            if outcome.flash_write_skipped_unchanged {
                "skipped_unchanged"
            } else {
                "ok"
            },
            outcome.message.clone(),
        );

        Ok(outcome)
    }

    fn sleep_if_enabled(&self, ms: u64, cancel: &AtomicBool) -> AulaResult<()> {
        if cancel.load(Ordering::Relaxed) {
            return Err(AulaError::Cancelled(
                "Operation cancelled before HID transfer".to_string(),
            ));
        }
        if !self.io_delays_enabled || ms == 0 {
            return Ok(());
        }
        let mut remaining = ms;
        while remaining > 0 {
            if cancel.load(Ordering::Relaxed) {
                return Err(AulaError::Cancelled(
                    "Operation cancelled during HID timing window".to_string(),
                ));
            }
            let slice = remaining.min(10);
            thread::sleep(Duration::from_millis(slice));
            remaining -= slice;
        }
        Ok(())
    }

    fn open_col06_rw(&self, located: &LocatedAulaDevice) -> AulaResult<Box<dyn HidTransport>> {
        if located.mode != ConnectionMode::UsbWired {
            return Err(AulaError::UnsupportedInCurrentMode(
                "AULA F87 Pro 520-byte configuration requires USB Wired mode".to_string(),
            ));
        }
        let path = located.col06_path.as_deref().ok_or_else(|| {
            AulaError::UnsupportedInCurrentMode(
                "MI_01&COL06 (0x06 520B) channel missing".to_string(),
            )
        })?;
        self.transport_factory.open_read_write(path, Some(1))
    }

    fn send_feature_with_retry(
        &self,
        transport: &mut dyn HidTransport,
        frame: &[u8],
        cancel: &AtomicBool,
    ) -> AulaResult<()> {
        for attempt in 1..=3 {
            if cancel.load(Ordering::Relaxed) {
                return Err(AulaError::Cancelled(
                    "Operation cancelled before SetFeature".to_string(),
                ));
            }
            match transport.set_feature_report(frame) {
                Ok(()) => return Ok(()),
                Err(err) => {
                    let mapped = map_core_err(err);
                    if attempt == 3
                        || matches!(
                            mapped,
                            AulaError::Disconnected(_)
                                | AulaError::AccessDenied(_)
                                | AulaError::Cancelled(_)
                        )
                    {
                        return Err(mapped);
                    }
                    self.sleep_if_enabled(70, cancel)?;
                }
            }
        }
        Err(AulaError::ProtocolError(
            "Exhausted SetFeature retries".to_string(),
        ))
    }

    /// Sends a persistent SetFeature write once without blind retries so uncertain
    /// hardware mutations are never repeated before re-reading device state.
    fn send_feature_write_once(
        &self,
        transport: &mut dyn HidTransport,
        frame: &[u8],
        cancel: &AtomicBool,
    ) -> AulaResult<()> {
        if cancel.load(Ordering::Relaxed) {
            return Err(AulaError::Cancelled(
                "Operation cancelled before persistent SetFeature write".to_string(),
            ));
        }
        transport.set_feature_report(frame).map_err(map_core_err)
    }

    fn read_f87pro_block(
        &self,
        transport: &mut dyn HidTransport,
        op: AllowedOpcode,
        sub: u8,
        len: usize,
        cancel: &AtomicBool,
    ) -> AulaResult<Vec<u8>> {
        let req = build_read_request(op, sub, len as u16)?;
        self.sleep_if_enabled(20, cancel)?;
        self.send_feature_with_retry(transport, &req, cancel)?;
        self.sleep_if_enabled(20, cancel)?;
        let raw = transport
            .get_feature_report(
                crate::protocol::FEATURE_DATA_REPORT_ID,
                crate::protocol::FEATURE_DATA_REPORT_LEN,
            )
            .map_err(map_core_err)?;
        parse_feature_response(&raw, op as u8, len)
    }

    fn read_verified_identity_with_fingerprint(
        &self,
        transport: &mut dyn HidTransport,
        cancel: &AtomicBool,
    ) -> AulaResult<(AulaModelVariant, [u8; 6])> {
        let fp = self.read_f87pro_block(transport, AllowedOpcode::GetIdentity, 1, 6, cancel)?;
        let fp_arr: [u8; 6] = fp.as_slice().try_into().map_err(|_| {
            AulaError::ProtocolError(format!(
                "Expected 6-byte 0x82 identity fingerprint, got {} bytes",
                fp.len()
            ))
        })?;
        let variant = identify_model(&fp_arr).ok_or_else(|| {
            AulaError::ProtocolError(format!(
                "Unrecognized keyboard 0x82 identity fingerprint [{}]; refusing write access",
                format_hex(&fp_arr)
            ))
        })?;
        Ok((variant, fp_arr))
    }

    fn require_f87pro_identity(
        &self,
        transport: &mut dyn HidTransport,
        cancel: &AtomicBool,
    ) -> AulaResult<()> {
        let (variant, _) = self.read_verified_identity_with_fingerprint(transport, cancel)?;
        if variant != AulaModelVariant::F87Pro {
            return Err(AulaError::UnsupportedInCurrentMode(format!(
                "Connected keyboard identified as {variant:?}; F87 Pro protocol writes require F87Pro fingerprint"
            )));
        }
        Ok(())
    }

    fn read_verified_led(
        &self,
        transport: &mut dyn HidTransport,
        cancel: &AtomicBool,
    ) -> AulaResult<[u8; LED_BLOCK_LEN]> {
        for attempt in 1..=5 {
            let bytes = self.read_f87pro_block(
                transport,
                AllowedOpcode::GetLedConfig,
                0,
                LED_BLOCK_LEN,
                cancel,
            )?;
            if led_signature_ok(&bytes) {
                let mut arr = [0u8; LED_BLOCK_LEN];
                arr.copy_from_slice(&bytes);
                return Ok(arr);
            }
            if attempt == 5 {
                return Err(AulaError::ProtocolError(
                    "LED configuration block failed 5A A5 signature after 5 read attempts"
                        .to_string(),
                ));
            }
            self.sleep_if_enabled(100, cancel)?;
        }
        Err(AulaError::ProtocolError("LED read failed".to_string()))
    }

    fn read_verified_rgb(
        &self,
        transport: &mut dyn HidTransport,
        cancel: &AtomicBool,
    ) -> AulaResult<[u8; RGB_PALETTE_LEN]> {
        for attempt in 1..=5 {
            let bytes = self.read_f87pro_block(
                transport,
                AllowedOpcode::GetRgbPalette,
                0,
                RGB_PALETTE_LEN,
                cancel,
            )?;
            if rgb_signature_ok(&bytes) {
                let mut arr = [0u8; RGB_PALETTE_LEN];
                arr.copy_from_slice(&bytes);
                return Ok(arr);
            }
            if attempt == 5 {
                return Err(AulaError::ProtocolError(
                    "RGB palette block failed 5A A5 signature at 0x1FA after 5 attempts"
                        .to_string(),
                ));
            }
            self.sleep_if_enabled(100, cancel)?;
        }
        Err(AulaError::ProtocolError(
            "RGB palette read failed".to_string(),
        ))
    }

    fn read_verified_matrix(
        &self,
        transport: &mut dyn HidTransport,
        layer: u8,
        cancel: &AtomicBool,
    ) -> AulaResult<[u8; MATRIX_LAYER_LEN]> {
        for attempt in 1..=5 {
            let bytes = self.read_f87pro_block(
                transport,
                AllowedOpcode::GetMatrix,
                layer,
                MATRIX_LAYER_LEN,
                cancel,
            )?;
            if matrix_signature_ok(&bytes) {
                let mut arr = [0u8; MATRIX_LAYER_LEN];
                arr.copy_from_slice(&bytes);
                return Ok(arr);
            }
            if attempt == 5 {
                return Err(AulaError::ProtocolError(format!(
                    "Keymap layer {layer} failed 00 00 5A A5 signature after 5 read attempts"
                )));
            }
            self.sleep_if_enabled(100, cancel)?;
        }
        Err(AulaError::ProtocolError("Matrix read failed".to_string()))
    }

    fn read_macros_table(
        &self,
        transport: &mut dyn HidTransport,
        cancel: &AtomicBool,
    ) -> AulaResult<[u8; MACRO_TABLE_LEN]> {
        let mut table = [0u8; MACRO_TABLE_LEN];
        for chunk in 0..MACRO_CHUNK_COUNT {
            let req = build_macro_chunk_request(AllowedOpcode::GetMacros, chunk, None)?;
            self.sleep_if_enabled(20, cancel)?;
            self.send_feature_with_retry(transport, &req, cancel)?;
            self.sleep_if_enabled(20, cancel)?;
            let raw = transport
                .get_feature_report(
                    crate::protocol::FEATURE_DATA_REPORT_ID,
                    crate::protocol::FEATURE_DATA_REPORT_LEN,
                )
                .map_err(map_core_err)?;
            let payload = parse_feature_response(&raw, AllowedOpcode::GetMacros as u8, 512)?;
            let start = usize::from(chunk) * 512;
            table[start..start + 512].copy_from_slice(&payload);
        }
        Ok(table)
    }

    fn write_and_verify_led(
        &self,
        transport: &mut dyn HidTransport,
        next: &[u8; LED_BLOCK_LEN],
        cancel: &AtomicBool,
    ) -> AulaResult<()> {
        let frame = build_feature_frame(AllowedOpcode::SetLedConfig, 0, 1, 0, next)?;
        self.sleep_if_enabled(60, cancel)?;
        self.sleep_if_enabled(20, cancel)?;
        self.send_feature_write_once(transport, &frame, cancel)?;
        self.sleep_if_enabled(60, cancel)?;
        let readback = self.read_verified_led(transport, cancel)?;
        if &readback != next {
            return Err(AulaError::ProtocolError(
                "LED configuration readback mismatch after 0x04 write".to_string(),
            ));
        }
        Ok(())
    }

    fn write_and_verify_rgb(
        &self,
        transport: &mut dyn HidTransport,
        next: &[u8; RGB_PALETTE_LEN],
        cancel: &AtomicBool,
    ) -> AulaResult<()> {
        let frame = build_feature_frame(AllowedOpcode::SetRgbPalette, 0, 1, 0, next)?;
        self.sleep_if_enabled(130, cancel)?;
        self.sleep_if_enabled(20, cancel)?;
        self.send_feature_write_once(transport, &frame, cancel)?;
        self.sleep_if_enabled(60, cancel)?;
        let readback = self.read_verified_rgb(transport, cancel)?;
        if &readback != next {
            return Err(AulaError::ProtocolError(
                "RGB palette readback mismatch after 0x0A write".to_string(),
            ));
        }
        Ok(())
    }

    fn write_and_verify_matrix(
        &self,
        transport: &mut dyn HidTransport,
        layer: u8,
        next: &[u8; MATRIX_LAYER_LEN],
        cancel: &AtomicBool,
    ) -> AulaResult<()> {
        let frame = build_feature_frame(AllowedOpcode::SetMatrix, layer, 1, 0, next)?;
        self.sleep_if_enabled(60, cancel)?;
        self.sleep_if_enabled(20, cancel)?;
        self.send_feature_write_once(transport, &frame, cancel)?;
        self.sleep_if_enabled(60, cancel)?;
        let readback = self.read_verified_matrix(transport, layer, cancel)?;
        if &readback != next {
            return Err(AulaError::ProtocolError(format!(
                "Keymap layer {layer} readback mismatch after 0x03 write"
            )));
        }
        Ok(())
    }

    fn write_and_verify_macros(
        &self,
        transport: &mut dyn HidTransport,
        next: &[u8; MACRO_TABLE_LEN],
        cancel: &AtomicBool,
    ) -> AulaResult<()> {
        self.sleep_if_enabled(60, cancel)?;
        for chunk in 0..MACRO_CHUNK_COUNT {
            let start = usize::from(chunk) * 512;
            let frame = build_macro_chunk_request(
                AllowedOpcode::SetMacros,
                chunk,
                Some(&next[start..start + 512]),
            )?;
            self.sleep_if_enabled(20, cancel)?;
            self.send_feature_write_once(transport, &frame, cancel)?;
        }
        self.sleep_if_enabled(60, cancel)?;
        let readback = self.read_macros_table(transport, cancel)?;
        if &readback != next {
            return Err(AulaError::ProtocolError(
                "Macro table readback mismatch after 0x05 write".to_string(),
            ));
        }
        Ok(())
    }

    fn read_per_key_block(
        &self,
        transport: &mut dyn HidTransport,
        cancel: &AtomicBool,
    ) -> AulaResult<Vec<u8>> {
        match self.read_f87pro_block(
            transport,
            AllowedOpcode::GetPerKey,
            0,
            PER_KEY_BLOCK_LEN,
            cancel,
        ) {
            Ok(bytes) => Ok(bytes),
            Err(AulaError::ProtocolError(_)) => self.read_f87pro_block(
                transport,
                AllowedOpcode::GetPerKey,
                0,
                PER_KEY_COMPACT_LEN,
                cancel,
            ),
            Err(other) => Err(other),
        }
    }

    fn write_and_verify_per_key(
        &self,
        transport: &mut dyn HidTransport,
        next: &[u8],
        cancel: &AtomicBool,
    ) -> AulaResult<()> {
        let frame = build_feature_frame(AllowedOpcode::SetPerKey, 0, 1, 0, next)?;
        self.sleep_if_enabled(60, cancel)?;
        self.sleep_if_enabled(20, cancel)?;
        self.send_feature_write_once(transport, &frame, cancel)?;
        self.sleep_if_enabled(130, cancel)?;
        let readback =
            self.read_f87pro_block(transport, AllowedOpcode::GetPerKey, 0, next.len(), cancel)?;
        if readback != next {
            return Err(AulaError::ProtocolError(
                "Per-key RGB readback mismatch after 0x06 write".to_string(),
            ));
        }
        Ok(())
    }

    fn save_tagged_backup(
        &self,
        guard: &mut SessionState,
        located: &LocatedAulaDevice,
        pages: Vec<String>,
    ) -> AulaResult<String> {
        let backup_id = format!(
            "hw_backup_{}",
            current_utc_rfc3339().replace([':', '.'], "-")
        );
        let fw = guard.overview.firmware_version.value.clone();
        let backup = HardwareBackupRecord::from_verified_pages(
            &backup_id,
            current_utc_rfc3339(),
            &located.vid_pid,
            fw,
            pages,
            StateOrigin::VerifiedHardware,
        )?;
        self.store.save_verified_backup(&backup)?;
        guard.last_verified_backup_id = Some(backup_id.clone());
        Ok(backup_id)
    }

    fn hydrate_profile_from_hardware(
        guard: &mut SessionState,
        led: &[u8; LED_BLOCK_LEN],
        rgb: &[u8; RGB_PALETTE_LEN],
        layer0: &[u8; MATRIX_LAYER_LEN],
        layer1: &[u8; MATRIX_LAYER_LEN],
        per_key: Option<&[u8]>,
    ) -> AulaResult<()> {
        let parsed = parse_led_block(led)?;
        guard.active_profile.lighting.effect = parsed.effect;
        guard.active_profile.lighting.brightness = parsed.brightness;
        guard.active_profile.lighting.speed = parsed.speed;
        guard.active_profile.lighting.rainbow_mode = parsed.color_index == 7;
        let palette_slot = if parsed.color_index < 7 {
            parsed.color_index
        } else {
            0
        };
        if let Some(color) = read_palette_color(rgb, parsed.effect_hw_id, palette_slot) {
            guard.active_profile.lighting.primary_color = color;
        }
        guard.active_profile.side_light.mode = parsed.side_mode;
        guard.active_profile.side_light.brightness = parsed.side_brightness;
        guard.active_profile.side_light.speed = parsed.side_speed;
        guard.active_profile.side_light.color = side_color_index_to_rgb(parsed.side_color_index);
        guard.active_profile.power.debounce_ms = parsed.debounce_stage;
        guard.active_profile.power.sleep_timer_minutes = parsed.sleep_minutes;
        guard.active_profile.keymap = extract_keymap_bindings(layer0, layer1);
        if let Some(pk) = per_key {
            guard.active_profile.per_key = extract_per_key_colors(pk)?;
        }
        guard.active_profile.state_origin = StateOrigin::VerifiedHardware;
        guard.active_profile.updated_at_utc = current_utc_rfc3339();
        Ok(())
    }

    fn execute_f87pro_command(
        &self,
        guard: &mut SessionState,
        located: &LocatedAulaDevice,
        command: &AulaCommand,
        cancel: &AtomicBool,
    ) -> AulaResult<CommandOutcome> {
        let mut transport = self.open_col06_rw(located)?;

        match command {
            AulaCommand::ReadHardwareState => {
                let pages = self.read_hardware_pages(&mut *transport, cancel)?;
                let HardwarePages {
                    variant,
                    fingerprint: fp,
                    led,
                    rgb,
                    layer0,
                    layer1,
                    ..
                } = &pages;
                let (variant, fp) = (*variant, *fp);

                let backup_id = self.save_tagged_backup(
                    guard,
                    located,
                    vec![
                        format!("led:{}", format_hex(led)),
                        format!("rgb:{}", format_hex(rgb)),
                        format!("layer0:{}", format_hex(layer0)),
                        format!("layer1:{}", format_hex(layer1)),
                    ],
                )?;

                self.apply_verified_pages(guard, located, &pages)?;
                info!(variant = ?variant, backup_id = %backup_id, "Verified F87 Pro identity and read live state");

                Ok(CommandOutcome {
                    executed: true,
                    dry_run: false,
                    state_origin: StateOrigin::VerifiedHardware,
                    message: format!(
                        "Verified {variant:?} via 0x82 [{}], hydrated live hardware state, and saved backup '{backup_id}'",
                        format_hex(&fp)
                    ),
                    planned_transfers: Vec::new(),
                    flash_write_skipped_unchanged: false,
                })
            }
            AulaCommand::PreviewLighting(cfg) | AulaCommand::CommitLighting(cfg) => {
                self.require_f87pro_identity(&mut *transport, cancel)?;
                let current_led = self.read_verified_led(&mut *transport, cancel)?;
                let current_rgb = if !cfg.rainbow_mode {
                    Some(self.read_verified_rgb(&mut *transport, cancel)?)
                } else {
                    None
                };

                let mut pages = vec![format!("led:{}", format_hex(&current_led))];
                if let Some(rgb) = &current_rgb {
                    pages.push(format!("rgb:{}", format_hex(rgb)));
                }
                let _ = self.save_tagged_backup(guard, located, pages)?;

                let next_led = apply_lighting_to_led_block(&current_led, cfg)?;
                let next_rgb = current_rgb
                    .as_ref()
                    .map(|rgb| apply_primary_color_to_palette(rgb, cfg.primary_color))
                    .transpose()?;

                let led_changed = next_led != current_led;
                let rgb_changed = match (&current_rgb, &next_rgb) {
                    (Some(cur), Some(nxt)) => cur != nxt,
                    _ => false,
                };
                if !led_changed && !rgb_changed {
                    return Ok(CommandOutcome {
                        executed: false,
                        dry_run: false,
                        state_origin: StateOrigin::VerifiedHardware,
                        message: "Lighting already matches live keyboard memory; skipped write"
                            .to_string(),
                        planned_transfers: Vec::new(),
                        flash_write_skipped_unchanged: true,
                    });
                }

                if rgb_changed && let Some(nxt_rgb) = &next_rgb {
                    self.write_and_verify_rgb(&mut *transport, nxt_rgb, cancel)?;
                }
                if led_changed {
                    self.write_and_verify_led(&mut *transport, &next_led, cancel)?;
                }

                guard.active_profile.lighting = cfg.clone();
                guard.active_profile.state_origin = StateOrigin::VerifiedHardware;
                guard.active_profile.updated_at_utc = current_utc_rfc3339();

                Ok(CommandOutcome {
                    executed: true,
                    dry_run: false,
                    state_origin: StateOrigin::VerifiedHardware,
                    message: "Applied lighting configuration and verified hardware readback"
                        .to_string(),
                    planned_transfers: Vec::new(),
                    flash_write_skipped_unchanged: false,
                })
            }
            AulaCommand::SetSideLight(cfg) => {
                self.require_f87pro_identity(&mut *transport, cancel)?;
                let current_led = self.read_verified_led(&mut *transport, cancel)?;
                let _ = self.save_tagged_backup(
                    guard,
                    located,
                    vec![format!("led:{}", format_hex(&current_led))],
                )?;
                let next_led = apply_side_light_to_led_block(&current_led, cfg)?;
                if next_led == current_led {
                    return Ok(CommandOutcome {
                        executed: false,
                        dry_run: false,
                        state_origin: StateOrigin::VerifiedHardware,
                        message:
                            "Side lighting already matches live keyboard memory; skipped write"
                                .to_string(),
                        planned_transfers: Vec::new(),
                        flash_write_skipped_unchanged: true,
                    });
                }
                self.write_and_verify_led(&mut *transport, &next_led, cancel)?;
                guard.active_profile.side_light = cfg.clone();
                guard.active_profile.state_origin = StateOrigin::VerifiedHardware;
                guard.active_profile.updated_at_utc = current_utc_rfc3339();
                Ok(CommandOutcome {
                    executed: true,
                    dry_run: false,
                    state_origin: StateOrigin::VerifiedHardware,
                    message: "Applied side-strip lighting (0x12..=0x15) and verified readback"
                        .to_string(),
                    planned_transfers: Vec::new(),
                    flash_write_skipped_unchanged: false,
                })
            }
            AulaCommand::PreviewPerKey(entries) => {
                self.require_f87pro_identity(&mut *transport, cancel)?;
                let frame = build_volatile_realtime_frame(entries)?;
                self.sleep_if_enabled(20, cancel)?;
                self.send_feature_with_retry(&mut *transport, &frame, cancel)?;
                Ok(CommandOutcome {
                    executed: true,
                    dry_run: false,
                    state_origin: guard.active_profile.state_origin,
                    message: format!(
                        "Sent volatile 0x08 real-time RGB frame for {} key(s) without modifying flash",
                        entries.len()
                    ),
                    planned_transfers: Vec::new(),
                    flash_write_skipped_unchanged: false,
                })
            }
            AulaCommand::CommitPerKey(entries) => {
                self.require_f87pro_identity(&mut *transport, cancel)?;
                let current_pk = self.read_per_key_block(&mut *transport, cancel)?;
                let current_led = self.read_verified_led(&mut *transport, cancel)?;
                let _ = self.save_tagged_backup(
                    guard,
                    located,
                    vec![
                        format!("led:{}", format_hex(&current_led)),
                        format!("perkey:{}", format_hex(&current_pk)),
                    ],
                )?;

                let next_pk = apply_per_key_colors(&current_pk, entries)?;
                let next_led = apply_custom_per_key_mode_to_led_block(&current_led)?;
                let pk_changed = next_pk != current_pk;
                let led_changed = next_led != current_led;
                if !pk_changed && !led_changed {
                    return Ok(CommandOutcome {
                        executed: false,
                        dry_run: false,
                        state_origin: StateOrigin::VerifiedHardware,
                        message: "Per-key RGB table already matches live hardware; skipped write"
                            .to_string(),
                        planned_transfers: Vec::new(),
                        flash_write_skipped_unchanged: true,
                    });
                }

                if pk_changed {
                    self.write_and_verify_per_key(&mut *transport, &next_pk, cancel)?;
                }
                if led_changed {
                    self.write_and_verify_led(&mut *transport, &next_led, cancel)?;
                }

                guard.active_profile.per_key = extract_per_key_colors(&next_pk)?;
                guard.active_profile.lighting.effect = LightingEffect::CustomPerKey;
                guard.active_profile.state_origin = StateOrigin::VerifiedHardware;
                guard.active_profile.updated_at_utc = current_utc_rfc3339();
                Ok(CommandOutcome {
                    executed: true,
                    dry_run: false,
                    state_origin: StateOrigin::VerifiedHardware,
                    message:
                        "Committed per-key RGB table (0x06 + custom mode) and verified readback"
                            .to_string(),
                    planned_transfers: Vec::new(),
                    flash_write_skipped_unchanged: false,
                })
            }
            AulaCommand::SetDebounce(stage) => {
                self.require_f87pro_identity(&mut *transport, cancel)?;
                let current_led = self.read_verified_led(&mut *transport, cancel)?;
                let _ = self.save_tagged_backup(
                    guard,
                    located,
                    vec![format!("led:{}", format_hex(&current_led))],
                )?;
                let next_led = apply_debounce_to_led_block(&current_led, *stage)?;
                if next_led == current_led {
                    return Ok(CommandOutcome {
                        executed: false,
                        dry_run: false,
                        state_origin: StateOrigin::VerifiedHardware,
                        message: "Debounce stage already matches hardware; skipped write"
                            .to_string(),
                        planned_transfers: Vec::new(),
                        flash_write_skipped_unchanged: true,
                    });
                }
                self.write_and_verify_led(&mut *transport, &next_led, cancel)?;
                guard.active_profile.power.debounce_ms = *stage;
                guard.active_profile.state_origin = StateOrigin::VerifiedHardware;
                guard.active_profile.updated_at_utc = current_utc_rfc3339();
                Ok(CommandOutcome {
                    executed: true,
                    dry_run: false,
                    state_origin: StateOrigin::VerifiedHardware,
                    message: format!("Updated debounce stage to {stage} and verified readback"),
                    planned_transfers: Vec::new(),
                    flash_write_skipped_unchanged: false,
                })
            }
            AulaCommand::SetSleepTimer(minutes) => {
                self.require_f87pro_identity(&mut *transport, cancel)?;
                let current_led = self.read_verified_led(&mut *transport, cancel)?;
                let _ = self.save_tagged_backup(
                    guard,
                    located,
                    vec![format!("led:{}", format_hex(&current_led))],
                )?;
                let next_led = apply_sleep_minutes_to_led_block(&current_led, *minutes)?;
                if next_led == current_led {
                    return Ok(CommandOutcome {
                        executed: false,
                        dry_run: false,
                        state_origin: StateOrigin::VerifiedHardware,
                        message: "Sleep timer already matches hardware; skipped write".to_string(),
                        planned_transfers: Vec::new(),
                        flash_write_skipped_unchanged: true,
                    });
                }
                self.write_and_verify_led(&mut *transport, &next_led, cancel)?;
                guard.active_profile.power.sleep_timer_minutes = *minutes;
                guard.active_profile.state_origin = StateOrigin::VerifiedHardware;
                guard.active_profile.updated_at_utc = current_utc_rfc3339();
                Ok(CommandOutcome {
                    executed: true,
                    dry_run: false,
                    state_origin: StateOrigin::VerifiedHardware,
                    message: format!("Updated sleep timer to {minutes} min and verified readback"),
                    planned_transfers: Vec::new(),
                    flash_write_skipped_unchanged: false,
                })
            }
            AulaCommand::ApplyKeymap(cfg) => {
                self.require_f87pro_identity(&mut *transport, cancel)?;
                let needs_macros = cfg
                    .bindings
                    .iter()
                    .any(|b| matches!(b.action, KeyAction::MacroRef { .. }));
                let macro_slots = if needs_macros {
                    let table = self.read_macros_table(&mut *transport, cancel)?;
                    macro_slot_map(&table)
                } else {
                    BTreeMap::new()
                };

                let has_base = cfg.bindings.is_empty()
                    || cfg.bindings.iter().any(|b| b.layer == KeyLayer::Base);
                let has_fn = cfg.bindings.iter().any(|b| b.layer == KeyLayer::Fn);

                let cur0 = if has_base {
                    Some(self.read_verified_matrix(&mut *transport, 0, cancel)?)
                } else {
                    None
                };
                let cur1 = if has_fn {
                    Some(self.read_verified_matrix(&mut *transport, 1, cancel)?)
                } else {
                    None
                };

                let mut pages = Vec::new();
                if let Some(m) = &cur0 {
                    pages.push(format!("layer0:{}", format_hex(m)));
                }
                if let Some(m) = &cur1 {
                    pages.push(format!("layer1:{}", format_hex(m)));
                }
                let _ = self.save_tagged_backup(guard, located, pages)?;

                let next0 = cur0
                    .as_ref()
                    .map(|m| apply_keymap_layer(m, KeyLayer::Base, cfg, &macro_slots))
                    .transpose()?;
                let next1 = cur1
                    .as_ref()
                    .map(|m| apply_keymap_layer(m, KeyLayer::Fn, cfg, &macro_slots))
                    .transpose()?;

                let ch0 = matches!((&cur0, &next0), (Some(a), Some(b)) if a != b);
                let ch1 = matches!((&cur1, &next1), (Some(a), Some(b)) if a != b);
                if !ch0 && !ch1 {
                    return Ok(CommandOutcome {
                        executed: false,
                        dry_run: false,
                        state_origin: StateOrigin::VerifiedHardware,
                        message: "Keymap matches live keyboard matrix; skipped write".to_string(),
                        planned_transfers: Vec::new(),
                        flash_write_skipped_unchanged: true,
                    });
                }

                if ch0 && let Some(m) = &next0 {
                    self.write_and_verify_matrix(&mut *transport, 0, m, cancel)?;
                }
                if ch1 && let Some(m) = &next1 {
                    self.write_and_verify_matrix(&mut *transport, 1, m, cancel)?;
                }

                guard.active_profile.keymap = cfg.clone();
                guard.active_profile.state_origin = StateOrigin::VerifiedHardware;
                guard.active_profile.updated_at_utc = current_utc_rfc3339();
                Ok(CommandOutcome {
                    executed: true,
                    dry_run: false,
                    state_origin: StateOrigin::VerifiedHardware,
                    message: "Applied keymap matrix and verified hardware readback".to_string(),
                    planned_transfers: Vec::new(),
                    flash_write_skipped_unchanged: false,
                })
            }
            AulaCommand::ApplyMacro(mac) => {
                self.require_f87pro_identity(&mut *transport, cancel)?;
                let current = self.read_macros_table(&mut *transport, cancel)?;
                let _ = self.save_tagged_backup(
                    guard,
                    located,
                    vec![format!("macros:{}", format_hex(&current))],
                )?;
                let (next, slot) = upsert_macro_in_table(&current, mac)?;
                if next == current {
                    return Ok(CommandOutcome {
                        executed: false,
                        dry_run: false,
                        state_origin: StateOrigin::VerifiedHardware,
                        message: "Macro table unchanged; skipped write".to_string(),
                        planned_transfers: Vec::new(),
                        flash_write_skipped_unchanged: true,
                    });
                }
                self.write_and_verify_macros(&mut *transport, &next, cancel)?;
                if let Some(existing) = guard
                    .active_profile
                    .macros
                    .iter_mut()
                    .find(|m| m.id == mac.id)
                {
                    *existing = mac.clone();
                } else {
                    guard.active_profile.macros.push(mac.clone());
                }
                guard.active_profile.state_origin = StateOrigin::VerifiedHardware;
                guard.active_profile.updated_at_utc = current_utc_rfc3339();
                Ok(CommandOutcome {
                    executed: true,
                    dry_run: false,
                    state_origin: StateOrigin::VerifiedHardware,
                    message: format!(
                        "Uploaded macro '{}' to slot {slot} and verified readback",
                        mac.name
                    ),
                    planned_transfers: Vec::new(),
                    flash_write_skipped_unchanged: false,
                })
            }
            AulaCommand::CreateVerifiedBackup => {
                self.require_f87pro_identity(&mut *transport, cancel)?;
                let led = self.read_verified_led(&mut *transport, cancel)?;
                let rgb = self.read_verified_rgb(&mut *transport, cancel)?;
                let layer0 = self.read_verified_matrix(&mut *transport, 0, cancel)?;
                let layer1 = self.read_verified_matrix(&mut *transport, 1, cancel)?;
                let macros = self.read_macros_table(&mut *transport, cancel)?;
                let backup_id = self.save_tagged_backup(
                    guard,
                    located,
                    vec![
                        format!("led:{}", format_hex(&led)),
                        format!("rgb:{}", format_hex(&rgb)),
                        format!("layer0:{}", format_hex(&layer0)),
                        format!("layer1:{}", format_hex(&layer1)),
                        format!("macros:{}", format_hex(&macros)),
                    ],
                )?;
                Self::hydrate_profile_from_hardware(guard, &led, &rgb, &layer0, &layer1, None)?;
                info!(backup_id = %backup_id, "Saved verified hardware backup");
                Ok(CommandOutcome {
                    executed: true,
                    dry_run: false,
                    state_origin: StateOrigin::VerifiedHardware,
                    message: format!("Created verified hardware backup '{backup_id}'"),
                    planned_transfers: Vec::new(),
                    flash_write_skipped_unchanged: false,
                })
            }
            AulaCommand::RestoreVerifiedBackup { backup_id } => {
                let backup = self.store.load_verified_backup(backup_id)?;
                // Pre-validate every page in the backup before issuing any hardware writes.
                for page in &backup.raw_pages_hex {
                    if let Some(hex_body) = page.strip_prefix("led:") {
                        let bytes = parse_hex_bytes(hex_body).map_err(|e| {
                            AulaError::StorageError(format!("Corrupt led backup hex: {e}"))
                        })?;
                        if !led_signature_ok(&bytes) {
                            return Err(AulaError::BackupRequired(
                                "Backup LED block lacks 5A A5 signature".to_string(),
                            ));
                        }
                    } else if let Some(hex_body) = page.strip_prefix("perkey:") {
                        let bytes = parse_hex_bytes(hex_body).map_err(|e| {
                            AulaError::StorageError(format!("Corrupt per-key backup hex: {e}"))
                        })?;
                        if !(bytes.len() == PER_KEY_BLOCK_LEN || bytes.len() == PER_KEY_COMPACT_LEN)
                        {
                            return Err(AulaError::BackupRequired(format!(
                                "Backup per-key block must be 384B or 378B, got {}B",
                                bytes.len()
                            )));
                        }
                    } else if let Some(hex_body) = page.strip_prefix("rgb:") {
                        let bytes = parse_hex_bytes(hex_body).map_err(|e| {
                            AulaError::StorageError(format!("Corrupt rgb backup hex: {e}"))
                        })?;
                        if !rgb_signature_ok(&bytes) {
                            return Err(AulaError::BackupRequired(
                                "Backup RGB palette lacks 5A A5 signature".to_string(),
                            ));
                        }
                    } else if let Some((layer, hex_body)) = page
                        .strip_prefix("layer0:")
                        .map(|h| (0u8, h))
                        .or_else(|| page.strip_prefix("layer1:").map(|h| (1u8, h)))
                    {
                        let bytes = parse_hex_bytes(hex_body).map_err(|e| {
                            AulaError::StorageError(format!("Corrupt matrix backup hex: {e}"))
                        })?;
                        if !matrix_signature_ok(&bytes) {
                            return Err(AulaError::BackupRequired(format!(
                                "Backup layer {layer} lacks 00 00 5A A5 signature"
                            )));
                        }
                    } else if let Some(hex_body) = page.strip_prefix("macros:") {
                        let bytes = parse_hex_bytes(hex_body).map_err(|e| {
                            AulaError::StorageError(format!("Corrupt macro backup hex: {e}"))
                        })?;
                        let table: [u8; MACRO_TABLE_LEN] = bytes.try_into().map_err(|_| {
                            AulaError::BackupRequired(
                                "Backup macro table must be 4096 bytes".into(),
                            )
                        })?;
                        let _ = parse_macro_table(&table)?;
                    }
                }
                self.require_f87pro_identity(&mut *transport, cancel)?;

                let mut restored_led: Option<[u8; LED_BLOCK_LEN]> = None;
                let mut restored_rgb: Option<[u8; RGB_PALETTE_LEN]> = None;
                let mut restored_l0: Option<[u8; MATRIX_LAYER_LEN]> = None;
                let mut restored_l1: Option<[u8; MATRIX_LAYER_LEN]> = None;
                let mut restored_pk: Option<Vec<u8>> = None;

                for page in &backup.raw_pages_hex {
                    if let Some(hex_body) = page.strip_prefix("led:") {
                        let bytes = parse_hex_bytes(hex_body).map_err(|e| {
                            AulaError::StorageError(format!("Corrupt led backup hex: {e}"))
                        })?;
                        if !led_signature_ok(&bytes) {
                            return Err(AulaError::BackupRequired(
                                "Backup LED block lacks 5A A5 signature".to_string(),
                            ));
                        }
                        let current = self.read_verified_led(&mut *transport, cancel)?;
                        let mut next = current;
                        for idx in [0x03usize, 0x09, 0x0A, 0x18]
                            .into_iter()
                            .chain(0x12..=0x15)
                            .chain(0x3A..=0x5D)
                        {
                            next[idx] = bytes[idx];
                        }
                        check_led_write(&current, &next)?;
                        if next != current {
                            self.write_and_verify_led(&mut *transport, &next, cancel)?;
                        }
                        restored_led = Some(next);
                    } else if let Some(hex_body) = page.strip_prefix("perkey:") {
                        let bytes = parse_hex_bytes(hex_body).map_err(|e| {
                            AulaError::StorageError(format!("Corrupt per-key backup hex: {e}"))
                        })?;
                        if !(bytes.len() == PER_KEY_BLOCK_LEN || bytes.len() == PER_KEY_COMPACT_LEN)
                        {
                            return Err(AulaError::BackupRequired(format!(
                                "Backup per-key block must be 384B or 378B, got {}B",
                                bytes.len()
                            )));
                        }
                        let current = self.read_per_key_block(&mut *transport, cancel)?;
                        let mut next = current.clone();
                        for slot in valid_hardware_slots() {
                            let s = usize::from(slot);
                            if s < PER_KEY_PLANE_LEN {
                                next[s] = bytes[s];
                                next[PER_KEY_PLANE_LEN + s] = bytes[PER_KEY_PLANE_LEN + s];
                                next[2 * PER_KEY_PLANE_LEN + s] = bytes[2 * PER_KEY_PLANE_LEN + s];
                            }
                        }
                        check_per_key_write(&current, &next)?;
                        if next != current {
                            self.write_and_verify_per_key(&mut *transport, &next, cancel)?;
                        }
                        restored_pk = Some(next);
                    } else if let Some(hex_body) = page.strip_prefix("rgb:") {
                        let bytes = parse_hex_bytes(hex_body).map_err(|e| {
                            AulaError::StorageError(format!("Corrupt rgb backup hex: {e}"))
                        })?;
                        if !rgb_signature_ok(&bytes) {
                            return Err(AulaError::BackupRequired(
                                "Backup RGB palette lacks 5A A5 signature".to_string(),
                            ));
                        }
                        let current = self.read_verified_rgb(&mut *transport, cancel)?;
                        let mut next = current;
                        next[21..294].copy_from_slice(&bytes[21..294]);
                        check_rgb_write(&current, &next)?;
                        if next != current {
                            self.write_and_verify_rgb(&mut *transport, &next, cancel)?;
                        }
                        restored_rgb = Some(next);
                    } else if let Some((layer, hex_body)) = page
                        .strip_prefix("layer0:")
                        .map(|h| (0u8, h))
                        .or_else(|| page.strip_prefix("layer1:").map(|h| (1u8, h)))
                    {
                        let bytes = parse_hex_bytes(hex_body).map_err(|e| {
                            AulaError::StorageError(format!("Corrupt matrix backup hex: {e}"))
                        })?;
                        if !matrix_signature_ok(&bytes) {
                            return Err(AulaError::BackupRequired(format!(
                                "Backup layer {layer} lacks 00 00 5A A5 signature"
                            )));
                        }
                        let current = self.read_verified_matrix(&mut *transport, layer, cancel)?;
                        let mut next = current;
                        for slot in valid_hardware_slots() {
                            if slot == 59 {
                                continue;
                            }
                            let off = usize::from(slot) * 4;
                            next[off..off + 4].copy_from_slice(&bytes[off..off + 4]);
                        }
                        check_matrix_write(&current, &next)?;
                        if next != current {
                            self.write_and_verify_matrix(&mut *transport, layer, &next, cancel)?;
                        }
                        if layer == 0 {
                            restored_l0 = Some(next);
                        } else {
                            restored_l1 = Some(next);
                        }
                    } else if let Some(hex_body) = page.strip_prefix("macros:") {
                        let bytes = parse_hex_bytes(hex_body).map_err(|e| {
                            AulaError::StorageError(format!("Corrupt macro backup hex: {e}"))
                        })?;
                        let table: [u8; MACRO_TABLE_LEN] = bytes.try_into().map_err(|_| {
                            AulaError::BackupRequired(
                                "Backup macro table must be 4096 bytes".into(),
                            )
                        })?;
                        let _ = parse_macro_table(&table)?;
                        let current = self.read_macros_table(&mut *transport, cancel)?;
                        if table != current {
                            self.write_and_verify_macros(&mut *transport, &table, cancel)?;
                        }
                    }
                }

                if let (Some(led), Some(rgb), Some(l0), Some(l1)) =
                    (&restored_led, &restored_rgb, &restored_l0, &restored_l1)
                {
                    Self::hydrate_profile_from_hardware(
                        guard,
                        led,
                        rgb,
                        l0,
                        l1,
                        restored_pk.as_deref(),
                    )?;
                } else if let Some(pk) = &restored_pk {
                    guard.active_profile.per_key = extract_per_key_colors(pk)?;
                }

                Ok(CommandOutcome {
                    executed: true,
                    dry_run: false,
                    state_origin: StateOrigin::VerifiedHardware,
                    message: format!("Restored verified hardware backup '{backup_id}' cleanly"),
                    planned_transfers: Vec::new(),
                    flash_write_skipped_unchanged: false,
                })
            }
            AulaCommand::SetReactiveMode(
                mode @ (ReactiveStreamMode::Music | ReactiveStreamMode::Telemetry),
            ) => {
                self.require_f87pro_identity(&mut *transport, cancel)?;
                let mode = *mode;
                let accent = guard.active_profile.lighting.primary_color;
                let delay_ms = if self.io_delays_enabled { 66 } else { 2 };
                let stop = Arc::new(AtomicBool::new(false));
                let worker_stop = Arc::clone(&stop);
                let mode_atomic = Arc::clone(&self.reactive_mode_code);
                let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<(), String>>(1);

                let handle = thread::Builder::new()
                    .name(format!("aula-reactive-{mode:?}"))
                    .spawn(move || {
                        run_reactive_worker_loop(
                            mode,
                            accent,
                            delay_ms,
                            transport,
                            worker_stop,
                            mode_atomic,
                            ready_tx,
                        );
                    })
                    .map_err(|e| {
                        AulaError::TransportBusy(format!(
                            "Failed to spawn reactive streaming thread: {e}"
                        ))
                    })?;

                match ready_rx.recv_timeout(Duration::from_secs(3)) {
                    Ok(Ok(())) => {
                        self.reactive_mode_code
                            .store(Self::reactive_mode_to_code(mode), Ordering::Release);
                        if let Ok(mut w) = self.reactive_worker.lock() {
                            *w = Some(ReactiveWorker {
                                stop,
                                handle: Some(handle),
                            });
                        }
                        Ok(CommandOutcome {
                            executed: true,
                            dry_run: false,
                            state_origin: guard.active_profile.state_origin,
                            message: format!(
                                "Started volatile 0x08 {mode:?} reactive streaming (~15 FPS, flash untouched)"
                            ),
                            planned_transfers: Vec::new(),
                            flash_write_skipped_unchanged: false,
                        })
                    }
                    Ok(Err(detail)) => {
                        stop.store(true, Ordering::Relaxed);
                        let _ = handle.join();
                        Err(AulaError::ProtocolError(format!(
                            "Reactive {mode:?} sampler startup failed: {detail}"
                        )))
                    }
                    Err(_) => {
                        stop.store(true, Ordering::Relaxed);
                        let _ = handle.join();
                        Err(AulaError::Timeout(format!(
                            "Timed out initializing {mode:?} reactive lighting stream"
                        )))
                    }
                }
            }
            AulaCommand::SetReactiveMode(ReactiveStreamMode::Off) => Ok(CommandOutcome {
                executed: true,
                dry_run: false,
                state_origin: guard.active_profile.state_origin,
                message: "Stopped volatile 0x08 reactive lighting stream".to_string(),
                planned_transfers: Vec::new(),
                flash_write_skipped_unchanged: false,
            }),
            other => Err(AulaError::CapabilityNotVerified {
                capability: format!("{:?}", other.required_capability()),
                reason: "Command is unsupported or awaits live verification on F87 Pro".to_string(),
            }),
        }
    }

    /// Updates local active profile draft in memory (never touches hardware).
    /// Always normalizes `state_origin` to `CachedLocal` so untrusted IPC callers
    /// cannot claim `VerifiedHardware` provenance.
    pub fn set_active_profile(&self, mut profile: AulaProfile) -> AulaResult<AulaStateSnapshot> {
        let mut guard = self
            .state
            .lock()
            .map_err(|_| AulaError::TransportBusy("Session state mutex poisoned".to_string()))?;
        profile.state_origin = StateOrigin::CachedLocal;
        guard.active_profile = profile;
        guard.revision += 1;
        Ok(build_snapshot(&guard, self.current_reactive_mode()))
    }

    pub fn diagnostics_bundle(&self) -> AulaResult<AulaDiagnosticsBundle> {
        let guard = self
            .state
            .lock()
            .map_err(|_| AulaError::TransportBusy("Session state mutex poisoned".to_string()))?;
        let session_started = guard.session.as_ref().map(|s| s.started_at_utc.clone());
        let audit_log: Vec<AuditEntry> = guard
            .audit_log
            .iter()
            .filter(|entry| {
                session_started
                    .as_deref()
                    .is_none_or(|started| entry.timestamp_utc.as_str() >= started)
            })
            .cloned()
            .collect();
        Ok(AulaDiagnosticsBundle {
            schema_version: "1.1.0".to_string(),
            exported_at_utc: current_utc_rfc3339(),
            revision: guard.revision,
            session: guard.session.clone(),
            overview: guard.overview.clone(),
            capabilities: guard.capabilities.clone(),
            active_profile_origin: guard.active_profile.state_origin,
            audit_log,
            notes: vec![
                "Diagnostics export is strictly read-only and contains no raw keystroke logs."
                    .to_string(),
                "Audit log is limited to the current hardware session when a keyboard is connected."
                    .to_string(),
                "CachedLocal profiles are never represented as VerifiedHardware backups."
                    .to_string(),
            ],
        })
    }
}

fn format_firmware_note(bcd_device: Option<u16>, fingerprint: Option<[u8; 6]>) -> String {
    match (bcd_device, fingerprint) {
        (Some(bcd), Some(fp)) => format!(
            "USB bcdDevice=0x{bcd:04X}, 0x82 revision fingerprint=[{}]; no safe vendor firmware string command exposed",
            format_hex(&fp)
        ),
        (None, Some(fp)) => format!(
            "0x82 revision fingerprint=[{}]; no safe vendor firmware string command exposed",
            format_hex(&fp)
        ),
        (Some(bcd), None) => format!(
            "USB bcdDevice=0x{bcd:04X}; 0x82 revision fingerprint not read in this session (no vendor firmware string command)"
        ),
        (None, None) => "Vendor firmware version query unverified".to_string(),
    }
}

fn map_core_err(err: SystemCoreError) -> AulaError {
    match err {
        SystemCoreError::AccessDenied(msg) => AulaError::AccessDenied(msg),
        SystemCoreError::Disconnected(msg) => AulaError::Disconnected(msg),
        SystemCoreError::Timeout { context, .. } => AulaError::Timeout(context),
        SystemCoreError::Cancelled(msg) => AulaError::Cancelled(msg),
        other => AulaError::Core(other),
    }
}

fn empty_overview(
    connection_state: ConnectionState,
    identity_status: HardwareIdentityStatus,
) -> DeviceOverview {
    DeviceOverview {
        connection_state,
        connection_mode: ConnectionMode::Disconnected,
        identity_status,
        vid_pid: None,
        manufacturer: None,
        product: None,
        serial_number: None,
        container_id: None,
        polling_rate_hz: TelemetryValue::unavailable("No keyboard connected"),
        firmware_version: TelemetryValue::unavailable("No keyboard connected"),
        battery_percent: TelemetryValue::unavailable("No keyboard connected"),
        battery_charging: TelemetryValue::unavailable("No keyboard connected"),
        channels: Vec::new(),
        official_software_warning: None,
    }
}

fn build_snapshot(guard: &SessionState, reactive_mode: ReactiveStreamMode) -> AulaStateSnapshot {
    AulaStateSnapshot {
        revision: guard.revision,
        initialized: guard.initialized,
        session: guard.session.clone(),
        overview: guard.overview.clone(),
        capabilities: guard.capabilities.clone(),
        active_profile: guard.active_profile.clone(),
        read_only_mode: guard.read_only_mode,
        reactive_mode,
        last_verified_hardware_backup_id: guard.last_verified_backup_id.clone(),
        audit_log: guard.audit_log.iter().cloned().collect(),
    }
}

fn run_reactive_worker_loop(
    mode: ReactiveStreamMode,
    accent: RgbColor,
    interval_ms: u64,
    mut transport: Box<dyn HidTransport>,
    stop: Arc<AtomicBool>,
    mode_atomic: Arc<AtomicU8>,
    ready_tx: mpsc::SyncSender<Result<(), String>>,
) {
    enum Sampler {
        Music(WasapiLoopbackCapture),
        Telemetry(CpuLoadSampler),
    }

    let mut sampler = match mode {
        ReactiveStreamMode::Music => match WasapiLoopbackCapture::open_default_render_loopback() {
            Ok(cap) => Sampler::Music(cap),
            Err(e) => {
                let _ = ready_tx.send(Err(e.to_string()));
                mode_atomic.store(0, Ordering::Release);
                return;
            }
        },
        ReactiveStreamMode::Telemetry => match CpuLoadSampler::new() {
            Ok(cpu) => Sampler::Telemetry(cpu),
            Err(e) => {
                let _ = ready_tx.send(Err(e.to_string()));
                mode_atomic.store(0, Ordering::Release);
                return;
            }
        },
        ReactiveStreamMode::Off => {
            let _ = ready_tx.send(Ok(()));
            mode_atomic.store(0, Ordering::Release);
            return;
        }
    };

    let _ = ready_tx.send(Ok(()));
    let mut consecutive_errors = 0u8;

    while !stop.load(Ordering::Relaxed) {
        let entries = match &mut sampler {
            Sampler::Music(cap) => match cap.sample_levels() {
                Ok(levels) => render_music_reactive_entries(&levels, accent),
                Err(e) => {
                    warn!(error = %e, "Music reactive audio capture error; stopping");
                    break;
                }
            },
            Sampler::Telemetry(cpu) => match cpu.sample() {
                Ok(sample) => render_telemetry_reactive_entries(&sample),
                Err(e) => {
                    warn!(error = %e, "CPU telemetry sample error; stopping");
                    break;
                }
            },
        };

        if let Ok(frame) = build_volatile_realtime_frame(&entries) {
            match transport.set_feature_report(&frame) {
                Ok(()) => consecutive_errors = 0,
                Err(SystemCoreError::Disconnected(_)) => {
                    warn!("Keyboard disconnected during volatile reactive streaming");
                    break;
                }
                Err(e) => {
                    consecutive_errors = consecutive_errors.saturating_add(1);
                    warn!(error = %e, consecutive_errors, "Reactive 0x08 SetFeature error");
                    if consecutive_errors >= 3 {
                        break;
                    }
                }
            }
        }

        let mut rem = interval_ms;
        while rem > 0 && !stop.load(Ordering::Relaxed) {
            let step = rem.min(15);
            thread::sleep(Duration::from_millis(step));
            rem -= step;
        }
    }

    mode_atomic.store(0, Ordering::Release);
}

fn push_audit(
    log: &mut VecDeque<AuditEntry>,
    command_name: &str,
    dry_run: bool,
    outcome: &str,
    detail: impl Into<String>,
) {
    if log.len() >= MAX_AUDIT_ENTRIES {
        log.pop_front();
    }
    log.push_back(AuditEntry {
        timestamp_utc: current_utc_rfc3339(),
        command_name: command_name.to_string(),
        dry_run,
        outcome: outcome.to_string(),
        detail: detail.into(),
    });
}
