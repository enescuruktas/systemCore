use crate::aula_bridge::AulaBridge;
use crate::control::{HidTransportOpener, NoopHidTransportOpener, find_hidpp_endpoint};
use crate::diagnostics::{PublicSanitizedDiagnostic, build_sanitized_diagnostic};
use crate::error::{AppError, AppResult};
use crate::lighting::LampEffectRunner;
use crate::policy::CommandPolicyGate;
use crate::state::{
    ActiveDeviceSession, AnalysisProgress, AppSnapshot, InspectionOutcomeSummary,
    PublicAudioEndpointState, PublicDeviceSummary, PublicLampArrayState, SessionConnectionState,
};
use crate::storage::{
    DeviceBindingRecord, LegacyMigrationStatus, LocalAppStore, STORAGE_SCHEMA_VERSION,
};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use system_core::{
    BluetoothInspectionSnapshot, BluetoothRadioState, Capability, CapabilityDecision,
    CapabilityState, DeviceFingerprint, EffectScope, GattServiceFingerprint, HidReportSignature,
    OperationClass, PairingState, PhysicalTransport, PolicyDenialReason, ProtocolEvidenceLevel,
    SessionGeneration, SystemCoreError, TelemetryValue, VerificationState, current_utc_rfc3339,
    sha256_hex,
};
use system_device_aula::{AulaService, AulaStateSnapshot, CommandOutcome, CommandRequest};
use system_devices::{
    DeviceRegistry, HidppClient, HidppDeviceState, ProtocolAnalyzer, ProtocolProfile,
    parse_and_validate_profile_json,
};
use system_discovery::{
    CorrelatedCandidate, RawDiscoverySnapshot, SubsystemDiscoveryError, WindowsHardwareDiscovery,
    correlate_candidates, normalize_container_id,
};
use system_transport::{
    AudioControlTransport, GattReadOnlyTransport, LampArrayTransport, MockAudioTransport,
    MockLampArrayTransport,
};

pub const WINDOWS_BT_SETTINGS_URI: &str = "ms-settings:bluetooth";
const DEFAULT_DISCOVERY_TIMEOUT: Duration = Duration::from_secs(6);
const DEFAULT_GATT_TIMEOUT: Duration = Duration::from_secs(8);

/// Abstraction for raw hardware discovery so `SystemCoreApp` can be tested deterministically
/// without touching physical hardware or Windows APIs.
pub trait AppDiscoveryBackend: Send + Sync {
    fn discover_raw(
        &self,
        include_unpaired_bt: bool,
        timeout: Duration,
        cancel: &AtomicBool,
    ) -> RawDiscoverySnapshot;
}

/// Real Windows discovery backend backed by `WindowsHardwareDiscovery`.
pub struct WindowsAppDiscoveryBackend {
    inner: WindowsHardwareDiscovery,
}

impl Default for WindowsAppDiscoveryBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl WindowsAppDiscoveryBackend {
    pub fn new() -> Self {
        Self {
            inner: WindowsHardwareDiscovery::new(),
        }
    }
}

impl AppDiscoveryBackend for WindowsAppDiscoveryBackend {
    fn discover_raw(
        &self,
        include_unpaired_bt: bool,
        timeout: Duration,
        cancel: &AtomicBool,
    ) -> RawDiscoverySnapshot {
        self.inner
            .discover_raw_snapshot(include_unpaired_bt, timeout, cancel)
    }
}

pub(crate) struct AppInternalState {
    pub(crate) revision: u64,
    session_salt: String,
    bluetooth_radio_state: BluetoothRadioState,
    discovery_errors: Vec<SubsystemDiscoveryError>,
    pub(crate) candidates: Vec<CorrelatedCandidate>,
    pub(crate) selected_runtime_id: Option<String>,
    selected_physical_key: Option<String>,
    pub(crate) selected_lamp_array_id: Option<String>,
    pub(crate) active_session: Option<ActiveDeviceSession>,
    analysis_progress: AnalysisProgress,
    pub(crate) last_updated_utc: String,
    registry: DeviceRegistry,
    pub(crate) policy: CommandPolicyGate,
    aula_bridge: AulaBridge,
}

/// Shared application layer (composition root) serving both Tauri desktop IPC and CLI product commands.
pub struct SystemCoreApp {
    discovery: Arc<dyn AppDiscoveryBackend>,
    gatt: Mutex<Box<dyn GattReadOnlyTransport>>,
    pub(crate) audio: Arc<Mutex<Box<dyn AudioControlTransport>>>,
    pub(crate) lighting: Arc<Mutex<Box<dyn LampArrayTransport>>>,
    pub(crate) hid_opener: Arc<dyn HidTransportOpener>,
    pub(crate) lamp_runner: Mutex<LampEffectRunner>,
    pub(crate) shortcut: crate::shortcut::ShortcutRunner,
    store: LocalAppStore,
    pub(crate) cancel_flag: Arc<AtomicBool>,
    pub(crate) state: Mutex<AppInternalState>,
}

impl SystemCoreApp {
    #[cfg(windows)]
    pub fn new_windows() -> AppResult<Self> {
        let store = LocalAppStore::default_local_store()?;
        let aula_service = Arc::new(AulaService::new_windows());
        Ok(Self::with_all_backends(
            Arc::new(WindowsAppDiscoveryBackend::new()),
            Box::new(system_transport::WindowsGattTransport),
            Box::new(system_transport::WindowsAudioTransport),
            Box::new(system_transport::WindowsLampArrayTransport),
            Arc::new(crate::control::WindowsHidTransportOpener),
            aula_service,
            store,
        ))
    }

    pub fn with_backends(
        discovery: Arc<dyn AppDiscoveryBackend>,
        gatt: Box<dyn GattReadOnlyTransport>,
        aula_service: Arc<AulaService>,
        store: LocalAppStore,
    ) -> Self {
        Self::with_all_backends(
            discovery,
            gatt,
            Box::new(MockAudioTransport::new()),
            Box::new(MockLampArrayTransport::new()),
            Arc::new(NoopHidTransportOpener),
            aula_service,
            store,
        )
    }

    pub fn with_all_backends(
        discovery: Arc<dyn AppDiscoveryBackend>,
        gatt: Box<dyn GattReadOnlyTransport>,
        audio: Box<dyn AudioControlTransport>,
        lighting: Box<dyn LampArrayTransport>,
        hid_opener: Arc<dyn HidTransportOpener>,
        aula_service: Arc<AulaService>,
        store: LocalAppStore,
    ) -> Self {
        let mut registry = DeviceRegistry::with_builtin_profiles();
        if let Ok(local_profiles) = store.list_local_profiles() {
            for profile in local_profiles {
                let _ = registry.register_local_protocol_profile(profile);
            }
        }

        let policy = CommandPolicyGate::new();
        let cancel_flag = policy.cancel_flag();
        let aula_bridge = AulaBridge::new(aula_service);
        let session_salt = format!("sys_{}", &sha256_hex(current_utc_rfc3339().as_bytes())[..8]);

        Self {
            discovery,
            gatt: Mutex::new(gatt),
            audio: Arc::new(Mutex::new(audio)),
            lighting: Arc::new(Mutex::new(lighting)),
            hid_opener,
            lamp_runner: Mutex::new(LampEffectRunner::default()),
            shortcut: Default::default(),
            store,
            cancel_flag,
            state: Mutex::new(AppInternalState {
                revision: 0,
                session_salt,
                bluetooth_radio_state: BluetoothRadioState::Unknown,
                discovery_errors: Vec::new(),
                candidates: Vec::new(),
                selected_runtime_id: None,
                selected_physical_key: None,
                selected_lamp_array_id: None,
                active_session: None,
                analysis_progress: AnalysisProgress {
                    active: false,
                    stage: "idle".to_string(),
                    message: "Ready".to_string(),
                    cancellable: false,
                },
                last_updated_utc: current_utc_rfc3339(),
                registry,
                policy,
                aula_bridge,
            }),
        }
    }

    pub fn store(&self) -> &LocalAppStore {
        &self.store
    }

    pub fn aula_service(&self) -> AppResult<Arc<AulaService>> {
        let guard = self
            .state
            .lock()
            .map_err(|_| AppError::Platform("App state mutex poisoned".to_string()))?;
        Ok(Arc::clone(guard.aula_bridge.service()))
    }

    pub(crate) fn stop_lamp_runner(&self) {
        if let Ok(mut runner) = self.lamp_runner.lock() {
            runner.stop();
        }
    }

    pub fn cancel_active(&self) -> AppResult<()> {
        self.cancel_flag.store(true, Ordering::SeqCst);
        self.stop_lamp_runner();
        self.stop_shortcut()?;
        if let Ok(guard) = self.state.lock() {
            let _ = guard.aula_bridge.service().cancel_active();
        }
        Ok(())
    }

    pub fn snapshot(&self) -> AppResult<AppSnapshot> {
        let guard = self
            .state
            .lock()
            .map_err(|_| AppError::Platform("App state mutex poisoned".to_string()))?;
        self.build_snapshot(&guard)
    }

    /// Runs strictly passive discovery (zero manufacturer-specific traffic, zero GATT reads).
    pub fn discover_devices(&self, include_unpaired_bt: Option<bool>) -> AppResult<AppSnapshot> {
        let prefs = self.store.load_preferences().unwrap_or_default();
        let include_unpaired = include_unpaired_bt.unwrap_or(prefs.include_unpaired_bluetooth);
        // A passive watcher must not reset the cancellation flag of a live operation.
        let passive_cancel = AtomicBool::new(false);

        let raw = self.discovery.discover_raw(
            include_unpaired,
            DEFAULT_DISCOVERY_TIMEOUT,
            &passive_cancel,
        );

        let mut guard = self
            .state
            .lock()
            .map_err(|_| AppError::Platform("App state mutex poisoned".to_string()))?;

        let correlated = correlate_candidates(&raw, &guard.session_salt);
        let target_changed = guard.selected_runtime_id.as_deref().is_some_and(|id| {
            let old = guard.candidates.iter().find(|c| c.public.runtime_id == id);
            let new = correlated.iter().find(|c| c.public.runtime_id == id);
            match (old, new) {
                (Some(a), Some(b)) => {
                    a.backend.physical_key != b.backend.physical_key
                        || a.backend.device_paths.len() != b.backend.device_paths.len()
                        || !a
                            .backend
                            .device_paths
                            .iter()
                            .all(|p| b.backend.device_paths.contains(p))
                        || a.public.transport != b.public.transport
                        || a.public.ambiguous_physical_identity
                            != b.public.ambiguous_physical_identity
                        || (a.public.connected != Some(false) && b.public.connected == Some(false))
                }
                (None, None) => false,
                _ => true,
            }
        });
        if target_changed || guard.selected_runtime_id.is_none() {
            guard.revision += 1
        }
        guard.bluetooth_radio_state = raw.bluetooth_radio_state;
        guard.discovery_errors = raw.subsystem_errors;
        let mut correlated = correlated;
        if !target_changed
            && let Some(id) = &guard.selected_runtime_id
            && let Some(old) = guard.candidates.iter().find(|c| &c.public.runtime_id == id)
            && let Some(new) = correlated.iter_mut().find(|c| &c.public.runtime_id == id)
            && new.public.battery_percent.value.is_none()
        {
            new.public.battery_percent = old.public.battery_percent.clone();
        }
        guard.candidates = correlated;
        guard.last_updated_utc = current_utc_rfc3339();

        // If an active target disappeared or became ambiguous, invalidate session & lock writes.
        if let Some(selected_id) = guard.selected_runtime_id.clone() {
            let still_present = guard
                .candidates
                .iter()
                .find(|c| c.public.runtime_id == selected_id)
                .cloned();
            match still_present {
                None if !target_changed => {}
                None => {
                    let next_gen = guard.policy.on_target_or_session_change(None, None);
                    guard.aula_bridge.deactivate();
                    if let Some(sess) = &mut guard.active_session {
                        sess.connection_state = SessionConnectionState::Disconnected;
                        sess.read_only_mode = true;
                        sess.write_unlocked = false;
                        sess.session_generation = next_gen;
                        sess.clear_providers();
                    }
                }
                Some(cand) => {
                    let transport_changed = guard
                        .active_session
                        .as_ref()
                        .is_some_and(|sess| sess.transport != cand.public.transport);
                    if transport_changed || target_changed {
                        let next_gen = guard.policy.on_target_or_session_change(
                            Some(selected_id),
                            Some(cand.public.transport),
                        );
                        guard.aula_bridge.deactivate();
                        if let Some(sess) = &mut guard.active_session {
                            sess.read_only_mode = true;
                            sess.write_unlocked = false;
                            sess.session_generation = next_gen;
                            sess.clear_providers();
                        }
                    }
                }
            }
        }

        let snapshot = self.build_snapshot(&guard)?;
        drop(guard);
        if target_changed {
            self.stop_shortcut()?;
        }
        Ok(snapshot)
    }

    /// Selects a discovered device by opaque `runtime_id`, bumping `SessionGeneration`,
    /// resetting write authorization, and preparing standard capability inspection.
    pub fn select_device(&self, runtime_id: &str) -> AppResult<AppSnapshot> {
        self.stop_lamp_runner();
        self.stop_shortcut()?;
        let mut guard = self
            .state
            .lock()
            .map_err(|_| AppError::Platform("App state mutex poisoned".to_string()))?;
        if guard.policy.channel_busy_flag().load(Ordering::Acquire) {
            return Err(AppError::PolicyDenied {
                reason: PolicyDenialReason::ChannelBusy,
                detail: "Wait for hardware I/O before changing the target".into(),
            });
        }
        let candidate = guard
            .candidates
            .iter()
            .find(|c| c.public.runtime_id == runtime_id)
            .cloned()
            .ok_or_else(|| {
                AppError::DeviceNotFound(format!("Unknown runtime_id '{runtime_id}'"))
            })?;

        let new_gen = guard.policy.on_target_or_session_change(
            Some(runtime_id.to_string()),
            Some(candidate.public.transport),
        );
        guard.analysis_progress.active = false;
        guard.selected_runtime_id = Some(runtime_id.to_string());
        guard.selected_physical_key = Some(candidate.backend.physical_key.clone());
        guard.selected_lamp_array_id = None;
        guard.aula_bridge.deactivate();

        let fp = build_fingerprint(&candidate, None);
        let analysis = ProtocolAnalyzer::analyze(fp, None, guard.registry.catalog(), new_gen);

        let conn_state = if candidate.public.pairing_state == PairingState::Unpaired {
            SessionConnectionState::NeedsPairing
        } else {
            SessionConnectionState::Selected
        };

        guard.active_session = Some(ActiveDeviceSession {
            runtime_id: runtime_id.to_string(),
            session_generation: new_gen,
            transport: candidate.public.transport,
            connection_state: conn_state,
            capabilities: analysis.capabilities.clone(),
            analysis,
            bluetooth_snapshot: None,
            last_inspection: None,
            read_only_mode: true,
            write_unlocked: false,
            aula_snapshot: None,
            audio_endpoints: Vec::new(),
            lamp_array: None,
            hidpp_snapshot: None,
            hidpp_status: None,
            receiver_settings: None,
            reconnect_attempts: 0,
            last_reconnect_attempt_utc: None,
        });
        guard.revision += 1;
        guard.last_updated_utc = current_utc_rfc3339();

        self.build_snapshot(&guard)
    }

    /// Inspects ONLY the currently selected device using standard OS APIs (GATT BAS/DIS/HOGP
    /// for BLE, ClassOfDevice/PnP for Classic, or scoped wired AULA verification if matched),
    /// matches known protocol signatures, and saves a validated local profile & binding.
    pub fn analyze_selected_device(&self, allow_uncached_gatt: bool) -> AppResult<AppSnapshot> {
        self.stop_shortcut()?;
        let (candidate, resolved_winrt_id, resolved_bt_address, generation) = {
            let mut guard = self
                .state
                .lock()
                .map_err(|_| AppError::Platform("App state mutex poisoned".to_string()))?;
            let selected_id = guard.selected_runtime_id.clone().ok_or_else(|| {
                AppError::DeviceNotFound("Select a device before running analysis".to_string())
            })?;
            let candidate = guard
                .candidates
                .iter()
                .find(|c| c.public.runtime_id == selected_id)
                .cloned()
                .ok_or_else(|| {
                    AppError::DeviceNotFound("Selected device is no longer present".to_string())
                })?;
            if guard.policy.channel_busy_flag().load(Ordering::Acquire)
                || guard.analysis_progress.active
            {
                return Err(AppError::PolicyDenied {
                    reason: PolicyDenialReason::ChannelBusy,
                    detail: "Device operation in progress".into(),
                });
            }
            let current_generation = guard.policy.generation();
            guard.policy.set_read_only_mode(true, current_generation)?;
            if let Some(session) = guard.active_session.as_mut() {
                session.read_only_mode = true;
                session.write_unlocked = false;
            }
            // Secondary WinRT resolution if PnP and WinRT records were not already merged.
            let winrt_id = candidate.backend.winrt_id.clone().or_else(|| {
                guard.candidates.iter().find_map(|other| {
                    let same_cid = candidate.backend.container_id.is_some()
                        && candidate.backend.container_id == other.backend.container_id;
                    let same_addr = candidate.backend.address_hash.is_some()
                        && candidate.backend.address_hash == other.backend.address_hash;
                    if (same_cid || same_addr) && other.backend.winrt_id.is_some() {
                        other.backend.winrt_id.clone()
                    } else {
                        None
                    }
                })
            });

            let bt_address = candidate.backend.bluetooth_address.or_else(|| {
                guard.candidates.iter().find_map(|other| {
                    let same_cid = candidate.backend.container_id.is_some()
                        && candidate.backend.container_id == other.backend.container_id;
                    let same_addr = candidate.backend.address_hash.is_some()
                        && candidate.backend.address_hash == other.backend.address_hash;
                    if (same_cid || same_addr) && other.backend.bluetooth_address.is_some() {
                        other.backend.bluetooth_address
                    } else {
                        None
                    }
                })
            });

            guard.analysis_progress = AnalysisProgress {
                active: true,
                stage: if allow_uncached_gatt {
                    "deep_inspecting".to_string()
                } else {
                    "inspecting".to_string()
                },
                message: format!(
                    "{} {} ({})...",
                    if allow_uncached_gatt {
                        "Deep inspecting"
                    } else {
                        "Inspecting"
                    },
                    candidate.public.display_label,
                    candidate.public.transport
                ),
                cancellable: true,
            };
            (candidate, winrt_id, bt_address, guard.policy.generation())
        };

        self.cancel_flag.store(false, Ordering::SeqCst);

        let mut bt_snapshot: Option<BluetoothInspectionSnapshot> = None;
        let mut gatt_error_note: Option<String> = None;
        let mut gatt_error_status: Option<&'static str> = None;
        let mut bt_handle_resolved = false;
        let mode_label = if allow_uncached_gatt {
            "uncached_deep".to_string()
        } else if matches!(
            candidate.public.transport,
            PhysicalTransport::BluetoothLe | PhysicalTransport::BluetoothClassic
        ) {
            "cached".to_string()
        } else {
            "pnp_only".to_string()
        };

        if matches!(
            candidate.public.transport,
            PhysicalTransport::BluetoothLe | PhysicalTransport::BluetoothClassic
        ) {
            if candidate.public.pairing_state == PairingState::Unpaired {
                gatt_error_status = Some("discovery_not_executed");
                gatt_error_note = Some(
                    "Device is not paired in Windows. Pair it in Windows Bluetooth Settings first."
                        .to_string(),
                );
            } else if resolved_winrt_id.is_some() || resolved_bt_address.is_some() {
                bt_handle_resolved = true;
                let mut gatt_guard = self
                    .gatt
                    .lock()
                    .map_err(|_| AppError::Platform("GATT transport mutex poisoned".to_string()))?;

                let res = if let Some(winrt_id) = &resolved_winrt_id {
                    let primary = gatt_guard.inspect_selected_bluetooth_device(
                        candidate.public.transport,
                        winrt_id,
                        allow_uncached_gatt,
                        DEFAULT_GATT_TIMEOUT,
                        &self.cancel_flag,
                    );
                    match primary {
                        Err(SystemCoreError::DeviceNotFound(_))
                            if resolved_bt_address.is_some() =>
                        {
                            gatt_guard.inspect_selected_bluetooth_by_address(
                                candidate.public.transport,
                                resolved_bt_address.unwrap_or(0),
                                allow_uncached_gatt,
                                DEFAULT_GATT_TIMEOUT,
                                &self.cancel_flag,
                            )
                        }
                        other => other,
                    }
                } else {
                    gatt_guard.inspect_selected_bluetooth_by_address(
                        candidate.public.transport,
                        resolved_bt_address.unwrap_or(0),
                        allow_uncached_gatt,
                        DEFAULT_GATT_TIMEOUT,
                        &self.cancel_flag,
                    )
                };

                match res {
                    Ok(snap) => bt_snapshot = Some(snap),
                    Err(err) => {
                        gatt_error_status = Some(match &err {
                            SystemCoreError::AccessDenied(_) => "access_denied",
                            SystemCoreError::Timeout { .. } => "timeout",
                            SystemCoreError::Cancelled(_) => "cancelled",
                            _ => "error",
                        });
                        let mapped = AppError::from(err);
                        gatt_error_note = Some(mapped.to_string());
                    }
                }
            } else {
                gatt_error_status = Some("discovery_not_executed");
                gatt_error_note = Some(
                    "GATT discovery not executed: no WinRT Bluetooth AssociationEndpoint ID or backend Bluetooth address was resolved for this PnP node. Click 'Scan Bluetooth & USB' and select the paired Bluetooth device entry."
                        .to_string(),
                );
            }
        }

        // Inspect Core Audio endpoints attached to the selected device (outside `self.state` lock).
        let mut audio_endpoints = Vec::new();
        if !candidate.backend.audio_endpoints.is_empty()
            && let Ok(mut audio_guard) = self.audio.lock()
        {
            for ep in &candidate.backend.audio_endpoints {
                if let Ok(vol_state) = audio_guard.read_volume(&ep.endpoint_id) {
                    audio_endpoints.push(PublicAudioEndpointState {
                        endpoint_key: ep.endpoint_key.clone(),
                        data_flow: vol_state.data_flow,
                        label: vol_state.label,
                        volume_scalar: vol_state.volume_scalar,
                        muted: vol_state.muted,
                        hardware_volume_supported: vol_state.hardware_volume_supported,
                        hardware_mute_supported: vol_state.hardware_mute_supported,
                        active: vol_state.active,
                    });
                }
            }
        }

        // Inspect Windows LampArray matched to the selected physical candidate.
        let mut matched_lamp_id: Option<String> = None;
        let mut lamp_array_state: Option<PublicLampArrayState> = None;
        if !candidate.public.ambiguous_physical_identity
            && let Ok(mut lamp_guard) = self.lighting.lock()
            && let Ok(arrays) =
                lamp_guard.enumerate_arrays(Duration::from_secs(2), &self.cancel_flag)
        {
            let matched = arrays.into_iter().find(|arr| {
                if let (Some(cand_cid), Some(arr_cid)) = (
                    candidate.backend.container_id.as_deref(),
                    arr.container_id.as_deref(),
                ) && let Some(norm_arr) = normalize_container_id(arr_cid)
                    && norm_arr == cand_cid
                {
                    return true;
                }
                candidate.public.vid.is_some()
                    && candidate.public.pid.is_some()
                    && arr.vid == candidate.public.vid
                    && arr.pid == candidate.public.pid
            });
            if let Some(arr) = matched {
                matched_lamp_id = Some(arr.device_id);
                lamp_array_state = Some(PublicLampArrayState {
                    array_key: format!(
                        "lamp_{}",
                        &sha256_hex(candidate.backend.physical_key.as_bytes())[..8]
                    ),
                    display_name: arr.display_name,
                    lamp_count: arr.lamp_count,
                    is_available: arr.is_available,
                    is_connected: arr.is_connected,
                    min_update_interval_ms: arr.min_update_interval_ms,
                    supports_virtual_keys: arr.supports_virtual_keys,
                    kind: arr.kind,
                    active_effect: None,
                });
            }
        }

        let mut guard = self
            .state
            .lock()
            .map_err(|_| AppError::Platform("App state mutex poisoned".to_string()))?;

        // Reject stale result if target or session generation changed during inspection.
        if guard.policy.generation() != generation
            || guard.selected_runtime_id.as_deref() != Some(&candidate.public.runtime_id)
        {
            guard.analysis_progress.active = false;
            return Err(AppError::PolicyDenied {
                reason: PolicyDenialReason::StaleGeneration,
                detail: "Discarded stale analysis result after target/session change".to_string(),
            });
        }

        let fp = build_fingerprint(&candidate, bt_snapshot.as_ref());
        let mut analysis = ProtocolAnalyzer::analyze(
            fp,
            bt_snapshot.as_ref(),
            guard.registry.catalog(),
            generation,
        );

        let mut aula_snapshot: Option<AulaStateSnapshot> = None;
        let mut conn_state = if candidate.public.pairing_state == PairingState::Unpaired {
            SessionConnectionState::NeedsPairing
        } else if gatt_error_note.is_some() {
            SessionConnectionState::Unreachable
        } else {
            SessionConnectionState::ConnectedReadOnly
        };

        if let Some(note) = &gatt_error_note {
            analysis.explanations.push(note.clone());
        }

        let vendor_gatt_services_found = bt_snapshot
            .as_ref()
            .map(|bt| bt.gatt_services.iter().filter(|s| !s.is_standard).count())
            .unwrap_or(0);
        let vendor_hid_collections_found = candidate
            .public
            .endpoints
            .iter()
            .filter(|e| e.hid_info.as_ref().is_some_and(|h| h.usage_page >= 0xFF00))
            .count();

        let last_inspection = Some(if let Some(err_msg) = &gatt_error_note {
            InspectionOutcomeSummary {
                performed_at_utc: current_utc_rfc3339(),
                mode: mode_label,
                status: gatt_error_status.unwrap_or("error").to_string(),
                message: err_msg.clone(),
                winrt_resolved: bt_handle_resolved,
                vendor_gatt_services_found,
                vendor_hid_collections_found,
            }
        } else if let Some(bt) = &bt_snapshot {
            let svc_count = bt.gatt_services.len();
            InspectionOutcomeSummary {
                performed_at_utc: current_utc_rfc3339(),
                mode: mode_label,
                status: if svc_count > 0 || bt.battery_percent.value.is_some() {
                    "success".to_string()
                } else {
                    "partial".to_string()
                },
                message: format!(
                    "GATT discovery succeeded: inspected {} GATT service(s) ({vendor_gatt_services_found} vendor/non-standard) and {vendor_hid_collections_found} vendor HID collection(s). {}",
                    svc_count,
                    if vendor_gatt_services_found == 0 && vendor_hid_collections_found == 0 {
                        "Zero vendor GATT services and zero vendor HID collections found on this Bluetooth transport."
                    } else if vendor_gatt_services_found == 0 {
                        "Zero vendor GATT services exposed; vendor HID metadata recorded (vendor writes remain locked until protocol is verified)."
                    } else {
                        "Non-standard GATT/HID metadata recorded (vendor writes remain locked until protocol is verified)."
                    }
                ),
                winrt_resolved: bt_handle_resolved,
                vendor_gatt_services_found,
                vendor_hid_collections_found,
            }
        } else {
            InspectionOutcomeSummary {
                performed_at_utc: current_utc_rfc3339(),
                mode: mode_label,
                status: "success".to_string(),
                message: format!(
                    "Standard PnP/HID metadata evaluated ({vendor_hid_collections_found} vendor HID collection(s))."
                ),
                winrt_resolved: bt_handle_resolved,
                vendor_gatt_services_found,
                vendor_hid_collections_found,
            }
        });

        // Only activate AULA wired bridge if deterministically matched to wired AULA 258A:010C.
        let mut last_inspection = last_inspection;
        if analysis.match_result.selected_adapter_id.as_deref() == Some("aula.wired_520")
            && !candidate.public.ambiguous_physical_identity
        {
            match guard.aula_bridge.activate_for_wired_target(
                &candidate.public.runtime_id,
                candidate.public.transport,
                candidate.public.vid,
                candidate.public.pid,
                candidate.backend.container_id.clone(),
                candidate.backend.device_paths.clone(),
            ) {
                Ok(Some(snap)) => {
                    if matches!(
                        snap.overview.identity_status,
                        system_device_aula::HardwareIdentityStatus::Verified { .. }
                    ) {
                        conn_state = SessionConnectionState::ConnectedVerified;
                        analysis.match_result.level = ProtocolEvidenceLevel::Verified;
                        merge_aula_capabilities(&mut analysis.capabilities, &snap, generation);
                        analysis.explanations.push(
                            "Wired AULA provider verified via 0x82 fingerprint and hydrated live hardware configuration."
                                .to_string(),
                        );
                        if let Some(insp) = &mut last_inspection {
                            insp.status = "success".to_string();
                            insp.message =
                                "Wired AULA F87 Pro verified via 0x82; live RGB, keymap, macro, and power configuration loaded."
                                    .to_string();
                        }
                    } else {
                        let reason = match &snap.overview.identity_status {
                            system_device_aula::HardwareIdentityStatus::UnverifiedCandidate {
                                reason,
                            } => reason.clone(),
                            _ => "0x82 verification did not complete".to_string(),
                        };
                        analysis
                            .explanations
                            .push(format!("Wired AULA verification notice: {reason}"));
                        if let Some(insp) = &mut last_inspection {
                            insp.status = "partial".to_string();
                            insp.message = format!(
                                "Matched aula.f87pro.wired_520, but 0x82 verification failed: {reason}"
                            );
                        }
                    }
                    aula_snapshot = Some(snap);
                }
                Ok(None) => {}
                Err(err) => {
                    analysis
                        .explanations
                        .push(format!("Wired AULA activation failed: {err}"));
                    if let Some(insp) = &mut last_inspection {
                        insp.status = "error".to_string();
                        insp.message = format!("Wired AULA activation failed: {err}");
                    }
                }
            }
        }

        // Emit operation-specific Core Audio capabilities independently of manufacturer matching.
        for ep in &audio_endpoints {
            if !ep.active {
                continue;
            }
            let is_capture = ep.data_flow.eq_ignore_ascii_case("Capture");
            let (vol_cap, mute_cap) = if is_capture {
                (Capability::MicVolumeControl, Capability::MicMuteControl)
            } else {
                (Capability::AudioVolumeControl, Capability::AudioMuteControl)
            };
            let detail = if ep.hardware_volume_supported {
                format!("Windows Core Audio hardware endpoint ({})", ep.label)
            } else {
                format!("Windows Core Audio software volume ({})", ep.label)
            };
            for cap in [vol_cap, mute_cap] {
                analysis.capabilities.retain(|c| c.capability != cap);
                analysis.capabilities.push(CapabilityDecision {
                    capability: cap,
                    state: CapabilityState::supported_with(detail.clone()),
                    verification: VerificationState::Verified,
                    allowed_operations: vec![
                        OperationClass::StandardReadOnly,
                        OperationClass::TemporaryWrite,
                    ],
                    reason_code: "windows_core_audio_verified".to_string(),
                    session_generation: generation,
                    provider_id: "windows.core_audio".to_string(),
                    endpoint_id: Some(ep.endpoint_key.clone()),
                    effect_scope: EffectScope::Temporary,
                    support_mode_hint: Some("Windows Core Audio".to_string()),
                });
            }
        }

        // Emit LampArray capability if matched to a Windows LampArray device.
        guard.selected_lamp_array_id = matched_lamp_id;
        if let Some(lamp) = &lamp_array_state {
            analysis
                .capabilities
                .retain(|c| c.capability != Capability::LampArrayLighting);
            analysis.capabilities.push(CapabilityDecision {
                capability: Capability::LampArrayLighting,
                state: if lamp.is_available {
                    CapabilityState::supported_with(format!(
                        "{} ({} lamps)",
                        lamp.display_name, lamp.lamp_count
                    ))
                } else {
                    CapabilityState::access_denied("Windows Dynamic Lighting ownership unavailable")
                },
                verification: if lamp.is_available {
                    VerificationState::Verified
                } else {
                    VerificationState::Partial
                },
                allowed_operations: if lamp.is_available {
                    vec![
                        OperationClass::StandardReadOnly,
                        OperationClass::TemporaryWrite,
                    ]
                } else {
                    vec![OperationClass::StandardReadOnly]
                },
                reason_code: "windows_lamparray".to_string(),
                session_generation: generation,
                provider_id: "windows.lamparray".to_string(),
                endpoint_id: Some(lamp.array_key.clone()),
                effect_scope: EffectScope::Temporary,
                support_mode_hint: Some("Windows Dynamic Lighting (Foreground)".to_string()),
            });
        }
        let mut receiver_settings = None;
        if let Some((path, iface)) = crate::control::receiver_endpoint(&candidate) {
            drop(guard);
            let mut status = None;
            let res = self.hid_opener.open_hid(&path, iface).and_then(|mut hid| {
                let result =
                    system_device_aula::protocol::rf24::read(hid.as_mut(), &self.cancel_flag);
                if result.is_ok() || matches!(&result, Err(SystemCoreError::Timeout { .. })) {
                    status = system_device_aula::protocol::rf24::battery(
                        hid.as_mut(),
                        &self.cancel_flag,
                    )
                    .ok()
                    .flatten();
                }
                result
            });
            guard = self
                .state
                .lock()
                .map_err(|_| AppError::Platform("App state mutex poisoned".into()))?;
            if guard.policy.generation() != generation
                || guard.selected_runtime_id.as_deref() != Some(&candidate.public.runtime_id)
            {
                guard.analysis_progress.active = false;
                return Err(AppError::PolicyDenied {
                    reason: PolicyDenialReason::StaleGeneration,
                    detail: "Discarded stale receiver inspection".into(),
                });
            }
            if let Some(percent) = status
                && let Some(c) = guard
                    .candidates
                    .iter_mut()
                    .find(|c| c.public.runtime_id == candidate.public.runtime_id)
            {
                c.public.battery_percent =
                    TelemetryValue::measured(percent, "Receiver GET_STATUS 0x4A");
                analysis
                    .explanations
                    .push(format!("2.4 GHz receiver battery {percent}% (GET_STATUS)"));
                analysis
                    .capabilities
                    .retain(|d| d.capability != Capability::BatteryRead);
                analysis.capabilities.push(CapabilityDecision {
                    capability: Capability::BatteryRead,
                    state: CapabilityState::supported_with("Receiver battery".to_string()),
                    verification: VerificationState::Verified,
                    allowed_operations: vec![OperationClass::VerifiedActiveQuery],
                    reason_code: "rf24_status".into(),
                    session_generation: generation,
                    provider_id: "aula.rf24".into(),
                    endpoint_id: Some("receiver_config".into()),
                    effect_scope: EffectScope::ReadOnly,
                    support_mode_hint: None,
                });
            }
            match res {
                Ok(page) => {
                    receiver_settings = Some(system_device_aula::protocol::rf24::settings(&page));
                    conn_state = SessionConnectionState::ConnectedVerified;
                    analysis.match_result.level = ProtocolEvidenceLevel::Verified;
                    analysis.match_result.selected_adapter_id = Some("aula.rf24".into());
                    analysis.explanations.push("2.4 GHz receiver returned the complete 128-byte configuration with valid checksums and signature. Confirm the F87 Pro model before saving.".into());
                    for cap in [
                        Capability::RgbControl,
                        Capability::SleepSettings,
                        Capability::DebounceSettings,
                    ] {
                        analysis.capabilities.retain(|d| d.capability != cap);
                        analysis.capabilities.push(CapabilityDecision {
                            capability: cap,
                            state: CapabilityState::supported_with(
                                "Receiver configuration read".to_string(),
                            ),
                            verification: VerificationState::Verified,
                            allowed_operations: vec![
                                OperationClass::VerifiedActiveQuery,
                                OperationClass::PersistentWrite,
                            ],
                            reason_code: "rf24_config_read".into(),
                            session_generation: generation,
                            provider_id: "aula.rf24".into(),
                            endpoint_id: Some("receiver_config".into()),
                            effect_scope: EffectScope::Persistent,
                            support_mode_hint: Some("F87 Pro 2.4 GHz".into()),
                        });
                    }
                }
                Err(e) => analysis.explanations.push(format!("2.4 GHz receiver: {e}")),
            }
        } else if candidate.public.vid == Some(0x3554) && candidate.public.pid == Some(0xfa07) {
            analysis.explanations.push("F87 Pro Bluetooth: the 20-byte HID collection does not establish the model-specific Bluetooth configuration protocol. Only standard Windows and GATT readings are enabled.".into());
        }
        // Run read-only Logitech HID++ 2.0 dynamic feature discovery if matched & HID++ TLC is accessible.
        let mut hidpp_snapshot = None;
        let mut hidpp_status = None;
        let is_hidpp_candidate = candidate.public.vid == Some(0x046d)
            && (candidate.public.pid == Some(0xb377)
                || analysis.match_result.selected_adapter_id.as_deref()
                    == Some("logitech.hidpp20")
                || find_hidpp_endpoint(&candidate).is_some());
        if is_hidpp_candidate
            && !candidate.public.ambiguous_physical_identity
            && let Some((hid_path, iface_num)) = find_hidpp_endpoint(&candidate)
        {
            let is_receiver = candidate.public.transport == PhysicalTransport::Receiver;
            let dev_idx = if is_receiver { 0 } else { 0xff };
            drop(guard);
            let hidpp_res = self
                .hid_opener
                .open_hid(&hid_path, iface_num)
                .map_err(HidppClient::map_transport_error)
                .and_then(|mut hid| {
                    let mut client = HidppClient::for_device(
                        candidate.public.pid == Some(0xb377),
                        self.hid_opener.software_seed(),
                    );
                    client.inspect_device(hid.as_mut(), dev_idx, is_receiver, &self.cancel_flag)
                });
            guard = self
                .state
                .lock()
                .map_err(|_| AppError::Platform("App state mutex poisoned".to_string()))?;
            if guard.policy.generation() != generation
                || guard.selected_runtime_id.as_deref() != Some(&candidate.public.runtime_id)
            {
                guard.analysis_progress.active = false;
                return Err(AppError::PolicyDenied {
                    reason: PolicyDenialReason::StaleGeneration,
                    detail: "Discarded stale HID++ inspection after target change".to_string(),
                });
            }
            match hidpp_res {
                Ok(hidpp) => {
                    let partial = hidpp.k380s
                        && hidpp.fn_lock.is_none()
                        && hidpp.hosts.is_empty()
                        && hidpp.controls.is_empty()
                        && hidpp.disabled_keys_mask.is_none()
                        && hidpp.os_platforms.is_empty();
                    hidpp_status = Some(if partial { "telemetry_only" } else { "ready" }.into());
                    if partial {
                        analysis.explanations.push("HID++ returned telemetry only. Wake the keyboard, close competing utilities, then reconnect. Export diagnostics if no controls appear.".into());
                    }
                    conn_state = SessionConnectionState::ConnectedVerified;
                    analysis.match_result.level = ProtocolEvidenceLevel::Verified;
                    analysis.match_result.selected_adapter_id = Some("logitech.hidpp20".into());
                    populate_hidpp_capabilities(&mut analysis.capabilities, &hidpp, generation);
                    if let Some(batt) = &hidpp.battery
                        && let Some(pct) = batt.percent
                        && let Some(cand_mut) = guard
                            .candidates
                            .iter_mut()
                            .find(|c| c.public.runtime_id == candidate.public.runtime_id)
                    {
                        cand_mut.public.battery_percent =
                            TelemetryValue::measured(pct, "Logitech HID++ 0x1004");
                    }
                    hidpp_snapshot = Some(hidpp);
                }
                Err(err) => {
                    let (code, message) = match err {
                        SystemCoreError::AccessDenied(_) => (
                            "access_denied",
                            "Close Options+ or other device utilities, then retry Analyze.",
                        ),
                        SystemCoreError::Timeout { .. } => (
                            "timeout",
                            "Wake the keyboard on this Bluetooth channel, then Reconnect.",
                        ),
                        SystemCoreError::Cancelled(_) => {
                            ("cancelled", "Inspection cancelled. Retry Analyze.")
                        }
                        SystemCoreError::ProtocolError(ref msg) if msg.contains("report ID") => (
                            "report_id",
                            "Missing HID++ report ID 0x11 for input or output. Check the Bluetooth HID driver.",
                        ),
                        SystemCoreError::ProtocolError(ref msg)
                            if msg.contains("model mismatch") =>
                        {
                            (
                                "model_mismatch",
                                "The returned model is different from the K380s. Select the correct device.",
                            )
                        }
                        SystemCoreError::ProtocolError(_) => (
                            "protocol",
                            "The ping or feature table could not be verified. Wake the keyboard, close conflicting software and Analyze again.",
                        ),
                        _ => (
                            "transport",
                            "Check Bluetooth pairing and reconnect. Export diagnostics if this persists.",
                        ),
                    };
                    hidpp_status = Some(code.into());
                    analysis
                        .explanations
                        .push(format!("HID++ [{code}] {message}"));
                }
            }
        } else if is_hidpp_candidate {
            hidpp_status = Some("endpoint_unavailable".into());
            analysis.explanations.push("HID++ requires a unique vendor input/output collection (K380s BLE FF43:0202, at least 20 bytes). Check pairing, wake the keyboard and reconnect.".into());
        }

        // Update candidate telemetry with standard BT snapshot if measured/cached.
        if let Some(bt) = &bt_snapshot
            && let Some(cand_mut) = guard
                .candidates
                .iter_mut()
                .find(|c| c.public.runtime_id == candidate.public.runtime_id)
        {
            if bt.battery_percent.value.is_some()
                && hidpp_snapshot
                    .as_ref()
                    .and_then(|s| s.battery.as_ref()?.percent)
                    .is_none()
            {
                cand_mut.public.battery_percent = bt.battery_percent.clone();
            }
            if let Some(conn) = bt.connected {
                cand_mut.public.connected = Some(conn);
            }
        }

        // Persist safe local draft profile when no vendor-specific trusted provider matched.
        let matched_vendor_provider = analysis
            .match_result
            .selected_adapter_id
            .as_deref()
            .is_some_and(|id| !system_devices::UNSIGNED_SAFE_ADAPTER_IDS.contains(&id));
        if !matched_vendor_provider {
            let _ = self
                .store
                .save_validated_profile_struct(&analysis.draft_local_profile);
        }
        let binding_id = format!(
            "bind_{}",
            &sha256_hex(candidate.backend.physical_key.as_bytes())[..12]
        );
        let now = current_utc_rfc3339();
        let binding = DeviceBindingRecord {
            schema_version: STORAGE_SCHEMA_VERSION.to_string(),
            binding_id: binding_id.clone(),
            display_label: candidate.public.display_label.clone(),
            transport: candidate.public.transport,
            category: candidate.public.category,
            vid: candidate.public.vid,
            pid: candidate.public.pid,
            preferred_profile_id: analysis
                .match_result
                .selected_profile_id
                .clone()
                .or_else(|| Some(analysis.draft_local_profile.profile_id.clone())),
            physical_key_hash: sha256_hex(candidate.backend.physical_key.as_bytes()),
            created_at_utc: now.clone(),
            last_seen_utc: now.clone(),
        };
        let _ = self.store.save_binding(&binding);
        if let Ok(mut prefs) = self.store.load_preferences() {
            prefs.last_selected_binding_id = Some(binding_id);
            let _ = self.store.save_preferences(&prefs);
        }

        guard.active_session = Some(ActiveDeviceSession {
            runtime_id: candidate.public.runtime_id,
            session_generation: generation,
            transport: candidate.public.transport,
            connection_state: conn_state,
            capabilities: analysis.capabilities.clone(),
            analysis,
            bluetooth_snapshot: bt_snapshot,
            last_inspection,
            read_only_mode: true,
            write_unlocked: false,
            aula_snapshot,
            audio_endpoints,
            lamp_array: lamp_array_state,
            hidpp_snapshot,
            hidpp_status,
            receiver_settings,
            reconnect_attempts: 0,
            last_reconnect_attempt_utc: None,
        });
        guard.analysis_progress = AnalysisProgress {
            active: false,
            stage: "complete".to_string(),
            message: "Analysis complete".to_string(),
            cancellable: false,
        };
        guard.revision += 1;
        guard.last_updated_utc = now;

        self.build_snapshot(&guard)
    }

    /// Re-discovers passively and reconnects ONLY to the currently selected physical device,
    /// always keeping writes locked until explicitly re-authorized.
    pub fn reconnect_selected(&self) -> AppResult<AppSnapshot> {
        let selected_physical_key = {
            let mut guard = self
                .state
                .lock()
                .map_err(|_| AppError::Platform("App state mutex poisoned".to_string()))?;
            let key = guard.selected_physical_key.clone().ok_or_else(|| {
                AppError::DeviceNotFound("No selected device to reconnect".to_string())
            })?;
            if let Some(sess) = &mut guard.active_session {
                sess.reconnect_attempts = sess.reconnect_attempts.saturating_add(1);
                sess.last_reconnect_attempt_utc = Some(current_utc_rfc3339());
            }
            key
        };

        let _ = self.discover_devices(None)?;

        let matched_runtime_id = {
            let guard = self
                .state
                .lock()
                .map_err(|_| AppError::Platform("App state mutex poisoned".to_string()))?;
            guard
                .candidates
                .iter()
                .find(|c| c.backend.physical_key == selected_physical_key)
                .map(|c| c.public.runtime_id.clone())
        };

        if let Some(id) = matched_runtime_id {
            let _ = self.select_device(&id)?;
            self.analyze_selected_device(true)
        } else {
            self.snapshot()
        }
    }

    /// Removes a remembered local device binding. Never alters Windows Bluetooth pairing.
    pub fn forget_device(&self, binding_id: &str) -> AppResult<AppSnapshot> {
        self.store.delete_binding(binding_id)?;
        let mut guard = self
            .state
            .lock()
            .map_err(|_| AppError::Platform("App state mutex poisoned".to_string()))?;
        guard.revision += 1;
        guard.last_updated_utc = current_utc_rfc3339();
        self.build_snapshot(&guard)
    }

    pub fn set_read_only_mode(
        &self,
        read_only: bool,
        generation: Option<u64>,
    ) -> AppResult<AppSnapshot> {
        if read_only {
            let guard = self
                .state
                .lock()
                .map_err(|_| AppError::Platform("App state mutex poisoned".into()))?;
            if generation.is_some_and(|g| g != guard.policy.generation().0) {
                return Err(AppError::PolicyDenied {
                    reason: PolicyDenialReason::StaleGeneration,
                    detail: "Changed session".into(),
                });
            }
            if guard.policy.channel_busy_flag().load(Ordering::Acquire) {
                return Err(AppError::PolicyDenied {
                    reason: PolicyDenialReason::ChannelBusy,
                    detail: "Wait for the pending hardware operation".into(),
                });
            }
            drop(guard);
            self.stop_shortcut()?;
        }
        let mut guard = self
            .state
            .lock()
            .map_err(|_| AppError::Platform("App state mutex poisoned".to_string()))?;
        let target_gen = generation
            .map(SessionGeneration)
            .unwrap_or_else(|| guard.policy.generation());
        if !read_only && guard.analysis_progress.active {
            return Err(AppError::PolicyDenied {
                reason: PolicyDenialReason::ChannelBusy,
                detail: "Wait for Analyze before unlocking".into(),
            });
        }
        guard.policy.set_read_only_mode(read_only, target_gen)?;
        if read_only
            && let Some(st) = guard
                .active_session
                .as_mut()
                .and_then(|s| s.hidpp_snapshot.as_mut())
            && let Some(id) = st.active_shortcut.take()
            && let Some(c) = st.controls.iter_mut().find(|c| c.info.control_id == id)
        {
            c.diverted = false;
        }
        let runtime_id = guard.selected_runtime_id.clone();
        let aula_snap = if let Some(id) = runtime_id.as_deref() {
            if guard.aula_bridge.current_snapshot(id).is_some() {
                Some(guard.aula_bridge.set_read_only(read_only)?)
            } else {
                None
            }
        } else {
            None
        };

        if let Some(sess) = &mut guard.active_session {
            sess.read_only_mode = read_only;
            sess.write_unlocked =
                !read_only && sess.analysis.match_result.level == ProtocolEvidenceLevel::Verified;
            if let Some(snap) = aula_snap {
                sess.aula_snapshot = Some(snap);
            }
        }
        guard.revision += 1;
        self.build_snapshot(&guard)
    }

    pub fn execute_aula_command(
        &self,
        generation: Option<u64>,
        request: CommandRequest,
    ) -> AppResult<(CommandOutcome, AppSnapshot)> {
        let mut guard = self
            .state
            .lock()
            .map_err(|_| AppError::Platform("App state mutex poisoned".to_string()))?;
        let sess = guard.active_session.clone().ok_or_else(|| {
            AppError::DeviceNotFound("No active device session selected".to_string())
        })?;
        let cand = guard
            .candidates
            .iter()
            .find(|c| c.public.runtime_id == sess.runtime_id)
            .cloned()
            .ok_or_else(|| {
                AppError::DeviceNotFound("Active candidate is no longer present".to_string())
            })?;
        let target_gen = generation
            .map(SessionGeneration)
            .unwrap_or(sess.session_generation);

        let AppInternalState {
            ref mut policy,
            ref aula_bridge,
            ..
        } = *guard;

        let (outcome, aula_snap) = aula_bridge.execute_gated(
            policy,
            &sess.runtime_id,
            sess.transport,
            target_gen,
            cand.public.ambiguous_physical_identity,
            request,
        )?;

        if let Some(active) = &mut guard.active_session {
            active.aula_snapshot = Some(aula_snap);
        }
        guard.revision += 1;
        let snap = self.build_snapshot(&guard)?;
        Ok((outcome, snap))
    }

    pub fn export_sanitized_diagnostics(&self) -> AppResult<PublicSanitizedDiagnostic> {
        let guard = self
            .state
            .lock()
            .map_err(|_| AppError::Platform("App state mutex poisoned".to_string()))?;
        let sess = guard.active_session.as_ref().ok_or_else(|| {
            AppError::DeviceNotFound(
                "Select and analyze a device before exporting diagnostics".to_string(),
            )
        })?;
        Ok(build_sanitized_diagnostic(
            sess,
            guard.bluetooth_radio_state,
        ))
    }

    pub fn list_local_profiles(&self) -> AppResult<Vec<ProtocolProfile>> {
        self.store.list_local_profiles()
    }

    pub fn save_local_profile(&self, raw_json: &str) -> AppResult<ProtocolProfile> {
        let profile = self.store.save_local_profile(raw_json)?;
        let mut guard = self
            .state
            .lock()
            .map_err(|_| AppError::Platform("App state mutex poisoned".to_string()))?;
        guard
            .registry
            .register_local_protocol_profile(profile.clone())?;
        guard.policy.invalidate_pending_approvals();
        guard.revision += 1;
        Ok(profile)
    }

    pub fn import_local_profile(&self, raw_json: &str) -> AppResult<ProtocolProfile> {
        // Re-validates strictly as untrusted unsigned local JSON.
        let _ = parse_and_validate_profile_json(raw_json, false)?;
        self.save_local_profile(raw_json)
    }

    pub fn delete_local_profile(&self, profile_id: &str) -> AppResult<()> {
        self.store.delete_local_profile(profile_id)?;
        let mut guard = self
            .state
            .lock()
            .map_err(|_| AppError::Platform("App state mutex poisoned".to_string()))?;
        let _ = guard.registry.remove_local_protocol_profile(profile_id);
        guard.policy.invalidate_pending_approvals();
        guard.revision += 1;
        Ok(())
    }

    pub fn legacy_migration_status(&self) -> LegacyMigrationStatus {
        self.store.inspect_legacy_migration()
    }

    pub fn approve_legacy_migration(&self) -> AppResult<LegacyMigrationStatus> {
        self.store.approve_legacy_migration()
    }

    pub(crate) fn build_snapshot(&self, guard: &AppInternalState) -> AppResult<AppSnapshot> {
        let bindings = self.store.list_bindings().unwrap_or_default();
        let local_profiles_count = self
            .store
            .list_local_profiles()
            .map(|v| v.len())
            .unwrap_or(0);

        let discovered_devices = guard
            .candidates
            .iter()
            .map(|c| {
                let key_hash = sha256_hex(c.backend.physical_key.as_bytes());
                let remembered = bindings
                    .iter()
                    .find(|b| b.physical_key_hash == key_hash)
                    .map(|b| b.binding_id.clone());
                PublicDeviceSummary {
                    runtime_id: c.public.runtime_id.clone(),
                    display_label: c.public.display_label.clone(),
                    category: c.public.category,
                    device_role: c.public.device_role,
                    transport: c.public.transport,
                    interfaces: c.public.interfaces.clone(),
                    endpoints: c.public.endpoints.clone(),
                    vid_pid: match (c.public.vid, c.public.pid) {
                        (Some(v), Some(p)) => Some(format!("{v:04X}:{p:04X}")),
                        _ => None,
                    },
                    manufacturer: c.public.manufacturer.clone(),
                    driver_provider: c.public.driver_provider.clone(),
                    model_name: c.public.model_name.clone(),
                    pairing_state: c.public.pairing_state,
                    connected: c.public.connected,
                    battery_percent: c.public.battery_percent.clone(),
                    is_keyboard_candidate: c.public.is_keyboard_candidate,
                    keyboard_evidence: c.public.keyboard_evidence.clone(),
                    duplicate_model_group_size: c.public.duplicate_model_group_size,
                    ambiguous_physical_identity: c.public.ambiguous_physical_identity,
                    remembered_binding_id: remembered,
                }
            })
            .collect();

        Ok(AppSnapshot {
            revision: guard.revision,
            session_generation: guard.policy.generation(),
            bluetooth_radio_state: guard.bluetooth_radio_state,
            bluetooth_settings_uri: WINDOWS_BT_SETTINGS_URI.to_string(),
            discovery_errors: guard.discovery_errors.clone(),
            discovered_devices,
            selected_device_id: guard.selected_runtime_id.clone(),
            active_session: guard.active_session.clone(),
            saved_bindings: bindings,
            local_profiles_count,
            analysis_progress: guard.analysis_progress.clone(),
            legacy_migration: self.store.inspect_legacy_migration(),
            last_updated_utc: guard.last_updated_utc.clone(),
        })
    }
}

fn build_fingerprint(
    candidate: &CorrelatedCandidate,
    bt_snapshot: Option<&BluetoothInspectionSnapshot>,
) -> DeviceFingerprint {
    let mut hid_signatures = Vec::new();
    for ep in &candidate.public.endpoints {
        if let Some(hid) = &ep.hid_info {
            hid_signatures.push(HidReportSignature {
                usage_page: hid.usage_page,
                usage: hid.usage,
                interface_number: hid.interface_number,
                input_len: hid.input_report_byte_length,
                output_len: hid.output_report_byte_length,
                feature_len: hid.feature_report_byte_length,
                report_ids: Vec::new(),
                report_entries: Vec::new(),
                access_state: Some(ep.access_state),
                descriptor_source: hid.descriptor_source,
                descriptor_sha256: None,
            });
        }
    }

    let mut gatt_services = Vec::new();
    let mut gatt_service_uuids = Vec::new();
    let mut gatt_characteristic_uuids = Vec::new();
    let mut manufacturer = candidate.public.manufacturer.clone();
    let mut model = candidate.public.model_name.clone();
    let mut hardware_revision = None;
    let mut firmware_revision = None;
    let mut vid = candidate.public.vid;
    let mut pid = candidate.public.pid;

    if let Some(bt) = bt_snapshot {
        for svc in &bt.gatt_services {
            gatt_service_uuids.push(svc.uuid.clone());
            let mut ch_uuids = Vec::new();
            for ch in &svc.characteristics {
                gatt_characteristic_uuids.push(ch.uuid.clone());
                ch_uuids.push(ch.uuid.clone());
            }
            gatt_services.push(GattServiceFingerprint {
                service_uuid: svc.uuid.clone(),
                characteristic_uuids: ch_uuids,
                is_standard: svc.is_standard,
            });
        }
        if let Some(dis) = &bt.device_info {
            if manufacturer.is_none() {
                manufacturer = dis.manufacturer.clone();
            }
            if model.is_none() {
                model = dis.model_number.clone();
            }
            hardware_revision = dis.hardware_revision.clone();
            firmware_revision = dis.firmware_revision.clone();
            if vid.is_none() {
                vid = dis.pnp_vid;
            }
            if pid.is_none() {
                pid = dis.pnp_pid;
            }
        }
    }

    DeviceFingerprint {
        schema_version: "2.0.0".to_string(),
        transport: candidate.public.transport,
        interfaces: candidate.public.interfaces.clone(),
        category: candidate.public.category,
        vid,
        pid,
        manufacturer,
        model,
        hardware_revision,
        firmware_revision,
        hid_signatures,
        gatt_services,
        gatt_service_uuids,
        gatt_characteristic_uuids,
        receiver_slot: None,
        name_hint: Some(candidate.public.display_label.clone()),
    }
}

fn merge_aula_capabilities(
    decisions: &mut Vec<CapabilityDecision>,
    snap: &AulaStateSnapshot,
    generation: SessionGeneration,
) {
    use system_device_aula::AulaCapabilityId;

    let map_cap = |id: &AulaCapabilityId| -> Option<Capability> {
        match id {
            AulaCapabilityId::RgbEffects | AulaCapabilityId::LightingParameters => {
                Some(Capability::RgbControl)
            }
            AulaCapabilityId::PerKeyRgb => Some(Capability::PerKeyRgb),
            AulaCapabilityId::SideLighting => Some(Capability::SideLighting),
            AulaCapabilityId::MusicReactiveLighting => Some(Capability::AudioSyncLighting),
            AulaCapabilityId::TelemetryReactiveLighting => Some(Capability::CpuReactiveLighting),
            AulaCapabilityId::KeyRemapping | AulaCapabilityId::FnLayerRemap => {
                Some(Capability::KeyRemap)
            }
            AulaCapabilityId::Macros => Some(Capability::Macros),
            AulaCapabilityId::SleepTimer => Some(Capability::SleepSettings),
            AulaCapabilityId::DebounceConfig => Some(Capability::DebounceSettings),
            _ => None,
        }
    };

    for entry in &snap.capabilities {
        if let Some(cap) = map_cap(&entry.id) {
            let is_supported = entry.state.is_supported();
            let decision = CapabilityDecision {
                capability: cap.clone(),
                state: entry.state.clone(),
                verification: if is_supported {
                    VerificationState::Verified
                } else {
                    VerificationState::Unverified
                },
                allowed_operations: if is_supported {
                    vec![
                        OperationClass::VerifiedActiveQuery,
                        OperationClass::TemporaryWrite,
                        OperationClass::PersistentWrite,
                    ]
                } else {
                    Vec::new()
                },
                reason_code: "aula_wired_520_verified".to_string(),
                session_generation: generation,
                provider_id: "aula.wired_520".to_string(),
                endpoint_id: None,
                effect_scope: EffectScope::Persistent,
                support_mode_hint: Some("USB Wired only".to_string()),
            };
            decisions.retain(|d| d.capability != cap);
            decisions.push(decision);
        }
    }
}

pub(crate) fn populate_hidpp_capabilities(
    decisions: &mut Vec<CapabilityDecision>,
    hidpp: &HidppDeviceState,
    generation: SessionGeneration,
) {
    decisions.retain(|d| d.provider_id != "logitech.hidpp20");

    let mut push_cap = |cap: Capability,
                        detail: &str,
                        reason: &str,
                        ops: Vec<OperationClass>,
                        scope: EffectScope| {
        decisions.retain(|d| d.capability != cap);
        decisions.push(CapabilityDecision {
            capability: cap,
            state: CapabilityState::supported_with(detail.to_string()),
            verification: VerificationState::Verified,
            allowed_operations: ops,
            reason_code: reason.to_string(),
            session_generation: generation,
            provider_id: "logitech.hidpp20".to_string(),
            endpoint_id: Some("hidpp_tlc".to_string()),
            effect_scope: scope,
            support_mode_hint: Some("Logitech HID++ 2.0".to_string()),
        });
    };

    if hidpp.battery.is_some() {
        push_cap(
            Capability::BatteryRead,
            "HID++ 0x1004 Unified Battery",
            "hidpp_unified_battery",
            vec![OperationClass::StandardReadOnly],
            EffectScope::ReadOnly,
        );
    }
    if !hidpp.firmware_versions.is_empty() {
        push_cap(
            Capability::FirmwareInfo,
            "HID++ 0x0003 Firmware Information",
            "hidpp_firmware_info",
            vec![OperationClass::StandardReadOnly],
            EffectScope::ReadOnly,
        );
    }
    if hidpp.fn_lock.is_some() {
        push_cap(
            Capability::FnLockControl,
            "HID++ Fn Inversion / Fn Lock",
            "hidpp_fn_lock",
            vec![
                OperationClass::VerifiedActiveQuery,
                OperationClass::PersistentWrite,
            ],
            EffectScope::Persistent,
        );
    }
    if hidpp.current_host.is_some()
        && hidpp
            .discovered_features
            .contains_key(&system_protocol::hidpp20::FEAT_CHANGE_HOST)
    {
        push_cap(
            Capability::HostSwitching,
            "HID++ 0x1814 Easy-Switch Host Switching",
            "hidpp_change_host",
            vec![
                OperationClass::VerifiedActiveQuery,
                OperationClass::TemporaryWrite,
            ],
            EffectScope::Temporary,
        );
    }
    if hidpp.controls.iter().any(|c| {
        (c.info.remappable && !c.diverted && !c.persistent_remap)
            || (hidpp.k380s && (c.safe_shortcut() || hidpp.active_shortcut.is_some()))
    }) {
        push_cap(
            Capability::ShortcutCustomization,
            "HID++ 0x1B04 temporary shortcut mapping",
            "hidpp_reprog_controls",
            vec![
                OperationClass::VerifiedActiveQuery,
                OperationClass::TemporaryWrite,
            ],
            EffectScope::Temporary,
        );
    }
    if !hidpp.os_platforms.is_empty() {
        push_cap(
            Capability::OsLayoutMode,
            "HID++ 0x4531 MultiPlatform OS layout",
            "hidpp_multiplatform",
            vec![
                OperationClass::VerifiedActiveQuery,
                OperationClass::PersistentWrite,
            ],
            EffectScope::Persistent,
        );
    }
    if hidpp.disableable_keys_mask.is_some_and(|v| v != 0) && hidpp.disabled_keys_mask.is_some() {
        push_cap(
            Capability::KeyDisableControl,
            "HID++ 0x4521 DisableKeys",
            "hidpp_disable_keys",
            vec![
                OperationClass::VerifiedActiveQuery,
                OperationClass::PersistentWrite,
            ],
            EffectScope::Persistent,
        );
    }
    if hidpp
        .dpi
        .as_ref()
        .is_some_and(|d| !d.supported_dpis.is_empty())
    {
        push_cap(
            Capability::MouseDpiControl,
            "HID++ 0x2201 AdjustableDpi",
            "hidpp_adjustable_dpi",
            vec![
                OperationClass::VerifiedActiveQuery,
                OperationClass::TemporaryWrite,
            ],
            EffectScope::Temporary,
        );
    }
}
