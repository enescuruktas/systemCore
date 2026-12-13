import type { AulaStateSnapshot, CapabilityState, DataProvenance } from "./aula";

export type PhysicalTransport =
  | "usb"
  | "receiver"
  | "bluetooth_classic"
  | "bluetooth_le"
  | "unknown";

export type InterfaceKind = "hid" | "gatt" | "audio" | "usb_raw" | "unknown";
export type DeviceCategory = "keyboard" | "mouse" | "headset" | "other";
export type DeviceRole =
  | "peripheral"
  | "internal_system"
  | "hub_or_controller"
  | "service_node";
export type PairingState = "paired" | "unpaired" | "pairing_required" | "unknown";
export type VerificationState = "verified" | "partial" | "unverified";
export type BluetoothRadioState =
  | "on"
  | "off"
  | "disabled"
  | "missing"
  | "access_denied"
  | "unknown";
export type ProtocolEvidenceLevel = "unknown" | "candidate" | "matched" | "verified";
export type SessionConnectionState =
  | "selected"
  | "analyzing"
  | "connected_read_only"
  | "connected_verified"
  | "needs_pairing"
  | "unreachable"
  | "disconnected";

export interface AppErrorDto {
  code: string;
  message: string;
  recoverable: boolean;
}

export interface TelemetryValue<T> {
  value: T | null;
  provenance: DataProvenance;
  observed_at_utc?: string | null;
  note?: string | null;
}

export interface EndpointSummary {
  interface_kind: InterfaceKind;
  access_state: string;
  hid_info?: {
    usage_page: number;
    usage: number;
    interface_number?: number | null;
    input_report_byte_length: number;
    output_report_byte_length: number;
    feature_report_byte_length: number;
  } | null;
  detail: string;
}

export interface PublicDeviceSummary {
  runtime_id: string;
  display_label: string;
  category: DeviceCategory;
  device_role: DeviceRole;
  transport: PhysicalTransport;
  interfaces: InterfaceKind[];
  endpoints: EndpointSummary[];
  vid_pid?: string | null;
  manufacturer?: string | null;
  driver_provider?: string | null;
  model_name?: string | null;
  pairing_state: PairingState;
  connected?: boolean | null;
  battery_percent: TelemetryValue<number>;
  is_keyboard_candidate: boolean;
  keyboard_evidence: string[];
  duplicate_model_group_size: number;
  ambiguous_physical_identity: boolean;
  remembered_binding_id?: string | null;
}

export interface CapabilityDecision {
  capability: string;
  state: CapabilityState;
  verification: VerificationState;
  allowed_operations: string[];
  reason_code: string;
  session_generation: number;
}

export interface ProtocolMatchCandidate {
  profile_id: string;
  display_name: string;
  adapter_id: string;
  level: ProtocolEvidenceLevel;
  score: number;
  matched_evidence: string[];
  missing_evidence: string[];
  reason_codes: string[];
}

export interface ProtocolMatchResult {
  level: ProtocolEvidenceLevel;
  selected_profile_id?: string | null;
  selected_adapter_id?: string | null;
  ambiguous: boolean;
  candidates: ProtocolMatchCandidate[];
  summary: string;
}

export interface AnalysisReport {
  fingerprint: {
    schema_version: string;
    transport: PhysicalTransport;
    interfaces: InterfaceKind[];
    category: DeviceCategory;
    vid?: number | null;
    pid?: number | null;
    manufacturer?: string | null;
    model?: string | null;
    hardware_revision?: string | null;
    firmware_revision?: string | null;
    gatt_service_uuids: string[];
    gatt_characteristic_uuids: string[];
  };
  match_result: ProtocolMatchResult;
  capabilities: CapabilityDecision[];
  draft_local_profile: ProtocolProfile;
  missing_evidence: string[];
  explanations: string[];
}

export interface GattServiceSummary {
  uuid: string;
  standard_name?: string | null;
  is_standard: boolean;
  access_outcome: string;
  characteristics: Array<{
    uuid: string;
    properties: {
      read: boolean;
      write: boolean;
      write_without_response: boolean;
      notify: boolean;
      indicate: boolean;
    };
    access_outcome: string;
  }>;
}

export interface BluetoothInspectionSnapshot {
  transport: PhysicalTransport;
  paired: PairingState;
  connected?: boolean | null;
  is_keyboard_candidate: boolean;
  keyboard_evidence: string[];
  gatt_services: GattServiceSummary[];
  battery_percent: TelemetryValue<number>;
  device_info?: {
    manufacturer?: string | null;
    model_number?: string | null;
    firmware_revision?: string | null;
    hardware_revision?: string | null;
    pnp_vid?: number | null;
    pnp_pid?: number | null;
    pnp_version?: number | null;
  } | null;
  hid_service_present: boolean;
  hid_access_outcome?: string | null;
  rfcomm_service_uuids: string[];
  notes: string[];
}

export interface InspectionOutcomeSummary {
  performed_at_utc: string;
  mode: string;
  status: string;
  message: string;
  winrt_resolved: boolean;
  vendor_gatt_services_found: number;
  vendor_hid_collections_found: number;
}

export interface PublicAudioEndpointState {
  endpoint_key: string;
  data_flow: string;
  label: string;
  volume_scalar: number;
  muted: boolean;
  hardware_volume_supported: boolean;
  hardware_mute_supported: boolean;
  active: boolean;
}

export interface PublicLampArrayState {
  array_key: string;
  display_name: string;
  lamp_count: number;
  is_available: boolean;
  is_connected: boolean;
  min_update_interval_ms: number;
  supports_virtual_keys: boolean;
  kind: string;
  active_effect?: string | null;
}

export interface HidppDeviceState {
  device_index: number;
  protocol_version: string;
  device_name?: string | null;
  firmware_versions: string[];
  discovered_features: Record<number, number>;
  feature_versions: Record<number, number>;
  active_shortcut?: number | null;
  k380s: boolean;
  original_fn?: boolean | null;
  original_mask?: number | null;
  original_os?: number | null;
  battery?: {
    percent?: number | null;
    level_flags: number;
    charging_status: string;
  } | null;
  fn_lock?: {
    feature_id: number;
    host_index: number;
    fn_inverted: boolean;
    default_inverted: boolean;
  } | null;
  host_count: number;
  current_host?: number | null;
  hosts: Array<{
    slot_index: number;
    friendly_name?: string | null;
    paired: boolean | null;
    bus_type?: number | null;
  }>;
  current_os_platform?: number | null;
  os_platforms: Array<{ index: number; label: string; os_mask: number }>;
  disableable_keys_mask?: number | null;
  disabled_keys_mask?: number | null;
  controls: Array<{
    info: {
      control_id: number;
      task_id: number;
      flags: number;
      divertable: boolean;
      remappable: boolean;
      fn_key: boolean;
      position: number;
      group: number;
      group_mask: number;
    };
    diverted: boolean;
    persistent_remap: boolean;
    remapped_cid?: number | null;
    original_cid?: number | null;
  }>;
  dpi?: {
    sensor_index: number;
    current_dpi: number;
    default_dpi: number;
    supported_dpis: number[];
  } | null;
  bolt_slots: Array<{
    slot_index: number;
    protocol_version: string;
    device_name?: string | null;
  }>;
  modified_settings: string[];
}

export interface ReceiverSettings {
  effect: number;
  custom: boolean;
  brightness: number | null;
  speed: number | null;
  sleep_seconds: number;
  debounce_ms: number;
  digest: string;
}

export type HardwareActionRequest =
  | { kind: "keyboard_lighting"; effect: number; brightness: number; speed: number; model_confirmed: boolean }
  | { kind: "keyboard_sleep"; minutes: number; model_confirmed: boolean }
  | { kind: "keyboard_debounce"; milliseconds: number; model_confirmed: boolean }
  | { kind: "audio_read_state"; endpoint_key: string }
  | { kind: "audio_set_volume"; endpoint_key: string; volume_scalar: number }
  | { kind: "audio_set_mute"; endpoint_key: string; muted: boolean }
  | { kind: "lamp_read_state" }
  | { kind: "lamp_set_static_color"; r: number; g: number; b: number; brightness: number }
  | { kind: "lamp_set_effect"; effect: string; r: number; g: number; b: number; brightness: number; speed: number }
  | { kind: "lamp_set_audio_reactive"; enabled: boolean; r: number; g: number; b: number; brightness: number }
  | { kind: "lamp_stop" }
  | { kind: "hidpp_inspect_device"; slot_index?: number | null }
  | { kind: "hidpp_set_fn_lock"; host_index: number; fn_inverted: boolean; persistent: boolean }
  | { kind: "hidpp_switch_host"; host_index: number }
  | { kind: "hidpp_set_os_layout"; host_index: number; os_platform_index: number }
  | { kind: "hidpp_set_disabled_keys"; disabled_mask: number }
  | { kind: "hidpp_set_shortcut_diversion"; control_id: number; divert: boolean; remap_control_id?: number | null; action?: SoftwareAction }
  | { kind: "hidpp_reset_modified_settings" }
  | { kind: "hidpp_set_mouse_dpi"; sensor_index: number; dpi: number };

export interface WriteApprovalToken {
  target_id: string;
  endpoint_id?: string | null;
  transport: PhysicalTransport;
  provider_id: string;
  generation: number;
  expected_revision: number;
  plan_hash: string;
  issued_at_unix_ms: number;
  expires_at_unix_ms: number;
}

export interface HardwareActionPlan {
  plan_id: string;
  target_id: string;
  endpoint_id?: string | null;
  transport: PhysicalTransport;
  provider_id: string;
  generation: number;
  expected_revision: number;
  action_summary: string;
  effect_scope: string;
  plan_hash: string;
  approval_token?: WriteApprovalToken | null;
  requires_explicit_confirmation: boolean;
}

export interface HardwareActionOutcome {
  success: boolean;
  provider_id: string;
  effect_scope: string;
  verified_readback: boolean;
  message: string;
  recovery_hint?: string | null;
  dry_run: boolean;
}

export interface ActiveDeviceSession {
  runtime_id: string;
  session_generation: number;
  transport: PhysicalTransport;
  connection_state: SessionConnectionState;
  analysis: AnalysisReport;
  bluetooth_snapshot?: BluetoothInspectionSnapshot | null;
  last_inspection?: InspectionOutcomeSummary | null;
  capabilities: CapabilityDecision[];
  read_only_mode: boolean;
  write_unlocked: boolean;
  aula_snapshot?: AulaStateSnapshot | null;
  audio_endpoints?: PublicAudioEndpointState[];
  lamp_array?: PublicLampArrayState | null;
  hidpp_snapshot?: HidppDeviceState | null;
  hidpp_status?: string | null;
  receiver_settings?: ReceiverSettings | null;
  reconnect_attempts: number;
  last_reconnect_attempt_utc?: string | null;
}

export interface DeviceBindingRecord {
  schema_version: string;
  binding_id: string;
  display_label: string;
  transport: PhysicalTransport;
  category: DeviceCategory;
  vid?: number | null;
  pid?: number | null;
  preferred_profile_id?: string | null;
  physical_key_hash: string;
  created_at_utc: string;
  last_seen_utc: string;
}

export interface ProtocolProfile {
  schema_version: string;
  profile_id: string;
  version: string;
  display_name: string;
  category: DeviceCategory;
  adapter_id: string;
  transport: PhysicalTransport;
  required_interfaces: InterfaceKind[];
  layout_ref?: string | null;
  standard_reads: string[];
  limits: {
    allow_vendor_writes: boolean;
    max_payload_bytes: number;
  };
  evidence_refs: string[];
  ui_hints: {
    summary: string;
    badge_label?: string | null;
  };
}

export interface LegacyMigrationStatus {
  detected: boolean;
  legacy_profile_count: number;
  legacy_backup_count: number;
  already_migrated: boolean;
  approved_at_utc?: string | null;
  notes: string[];
}

export interface PublicSanitizedDiagnostic {
  schema_version: string;
  export_id: string;
  exported_at_utc: string;
  app_version: string;
  os_family: string;
  bluetooth_radio_state: BluetoothRadioState;
  transport: PhysicalTransport;
  category: DeviceCategory;
  interfaces: InterfaceKind[];
  vid_pid?: string | null;
  manufacturer?: string | null;
  model?: string | null;
  hardware_revision?: string | null;
  firmware_revision?: string | null;
  gatt_service_uuids: string[];
  gatt_characteristic_uuids: string[];
  match_level: ProtocolEvidenceLevel;
  matched_profile_id?: string | null;
  match_reason_codes: string[];
  hidpp_status?: string | null;
  hidpp_features?: string[];
  missing_evidence: string[];
  capability_summary: Array<{
    capability: string;
    state_kind: string;
    verification: string;
    reason_code: string;
  }>;
  privacy_guarantees: string[];
}

export interface AppSnapshot {
  revision: number;
  session_generation: number;
  bluetooth_radio_state: BluetoothRadioState;
  bluetooth_settings_uri: string;
  discovery_errors: Array<{ subsystem: string; message: string }>;
  discovered_devices: PublicDeviceSummary[];
  selected_device_id?: string | null;
  active_session?: ActiveDeviceSession | null;
  saved_bindings: DeviceBindingRecord[];
  local_profiles_count: number;
  analysis_progress: {
    active: boolean;
    stage: string;
    message: string;
    cancellable: boolean;
  };
  legacy_migration: LegacyMigrationStatus;
  last_updated_utc: string;
}

export type MacroStep = { kind: "key_down"; hid_usage: number } | { kind: "key_up"; hid_usage: number } | { kind: "delay_ms"; ms: number };
export type SoftwareAction =
  | { kind: "power" } | { kind: "launch"; program: number } | { kind: "macro"; steps: MacroStep[]; repeat: number }
  | { kind: "by_app"; rules: { exe: string; action: SoftwareAction }[]; fallback: SoftwareAction | null };
