use crate::storage::{DeviceBindingRecord, LegacyMigrationStatus};
use serde::{Deserialize, Serialize};
use system_core::{
    BluetoothInspectionSnapshot, BluetoothRadioState, CapabilityDecision, DeviceCategory,
    DeviceRole, InterfaceKind, PairingState, PhysicalTransport, SessionGeneration, TelemetryValue,
};
use system_device_aula::AulaStateSnapshot;
use system_devices::{AnalysisReport, HidppDeviceState};
use system_discovery::{EndpointSummary, SubsystemDiscoveryError};

/// Public, privacy-safe summary of a discovered device candidate.
/// Contains opaque `runtime_id` and zero OS paths, MACs, serials, or container IDs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PublicDeviceSummary {
    pub runtime_id: String,
    pub display_label: String,
    pub category: DeviceCategory,
    pub device_role: DeviceRole,
    pub transport: PhysicalTransport,
    pub interfaces: Vec<InterfaceKind>,
    pub endpoints: Vec<EndpointSummary>,
    pub vid_pid: Option<String>,
    pub manufacturer: Option<String>,
    pub driver_provider: Option<String>,
    pub model_name: Option<String>,
    pub pairing_state: PairingState,
    pub connected: Option<bool>,
    pub battery_percent: TelemetryValue<u8>,
    pub is_keyboard_candidate: bool,
    pub keyboard_evidence: Vec<String>,
    pub duplicate_model_group_size: usize,
    pub ambiguous_physical_identity: bool,
    pub remembered_binding_id: Option<String>,
}

/// Connection lifecycle state for the active target session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionConnectionState {
    Selected,
    Analyzing,
    ConnectedReadOnly,
    ConnectedVerified,
    NeedsPairing,
    Unreachable,
    Disconnected,
}

/// Structured outcome of the most recent standard or deep inspection pass.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InspectionOutcomeSummary {
    pub performed_at_utc: String,
    pub mode: String,
    pub status: String,
    pub message: String,
    pub winrt_resolved: bool,
    pub vendor_gatt_services_found: usize,
    pub vendor_hid_collections_found: usize,
}

/// Public, privacy-safe summary of a Windows Core Audio endpoint on the selected device.
/// Uses opaque `endpoint_key` (never raw Windows `IMMDevice` IDs).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PublicAudioEndpointState {
    pub endpoint_key: String,
    pub data_flow: String,
    pub label: String,
    pub volume_scalar: f32,
    pub muted: bool,
    pub hardware_volume_supported: bool,
    pub hardware_mute_supported: bool,
    pub active: bool,
}

/// Public, privacy-safe summary of a Windows HID `LampArray` device on the selected target.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PublicLampArrayState {
    pub array_key: String,
    pub display_name: String,
    pub lamp_count: i32,
    pub is_available: bool,
    pub is_connected: bool,
    pub min_update_interval_ms: u64,
    pub supports_virtual_keys: bool,
    pub kind: String,
    pub active_effect: Option<String>,
}

/// Active device session state exposed to UI and CLI product commands.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActiveDeviceSession {
    pub runtime_id: String,
    pub session_generation: SessionGeneration,
    pub transport: PhysicalTransport,
    pub connection_state: SessionConnectionState,
    pub analysis: AnalysisReport,
    pub bluetooth_snapshot: Option<BluetoothInspectionSnapshot>,
    pub last_inspection: Option<InspectionOutcomeSummary>,
    pub capabilities: Vec<CapabilityDecision>,
    pub read_only_mode: bool,
    pub write_unlocked: bool,
    pub aula_snapshot: Option<AulaStateSnapshot>,
    #[serde(default)]
    pub audio_endpoints: Vec<PublicAudioEndpointState>,
    #[serde(default)]
    pub lamp_array: Option<PublicLampArrayState>,
    #[serde(default)]
    pub hidpp_snapshot: Option<HidppDeviceState>,
    #[serde(default)]
    pub hidpp_status: Option<String>,
    #[serde(default)]
    pub receiver_settings: Option<system_device_aula::protocol::rf24::ReceiverSettings>,
    pub reconnect_attempts: u32,
    pub last_reconnect_attempt_utc: Option<String>,
}
impl ActiveDeviceSession {
    pub(crate) fn clear_providers(&mut self) {
        self.receiver_settings = None;
        self.hidpp_snapshot = None;
        if self.hidpp_status.is_some() {
            self.hidpp_status = Some("reconnect_required".into())
        }
        self.aula_snapshot = None;
        self.bluetooth_snapshot = None;
        self.audio_endpoints.clear();
        self.lamp_array = None;
        self.capabilities.clear();
        self.analysis.capabilities.clear();
        self.analysis.match_result.level = system_core::ProtocolEvidenceLevel::Unknown;
        self.connection_state = SessionConnectionState::Disconnected;
    }
}

/// Progress indicator for bounded discovery and protocol analysis.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnalysisProgress {
    pub active: bool,
    pub stage: String,
    pub message: String,
    pub cancellable: bool,
}

/// Top-level application state snapshot consumed by Tauri and CLI product commands.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSnapshot {
    pub revision: u64,
    pub session_generation: SessionGeneration,
    pub bluetooth_radio_state: BluetoothRadioState,
    pub bluetooth_settings_uri: String,
    pub discovery_errors: Vec<SubsystemDiscoveryError>,
    pub discovered_devices: Vec<PublicDeviceSummary>,
    pub selected_device_id: Option<String>,
    pub active_session: Option<ActiveDeviceSession>,
    pub saved_bindings: Vec<DeviceBindingRecord>,
    pub local_profiles_count: usize,
    pub analysis_progress: AnalysisProgress,
    pub legacy_migration: LegacyMigrationStatus,
    pub last_updated_utc: String,
}
