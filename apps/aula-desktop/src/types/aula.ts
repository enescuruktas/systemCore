export type DataProvenance =
  | "measured"
  | "estimated"
  | "cached"
  | "unverified"
  | "unavailable";

export interface TelemetryValue<T> {
  value: T | null;
  provenance: DataProvenance;
  observed_at_utc?: string | null;
  note?: string | null;
}

export type CapabilityState =
  | { status: "supported"; detail?: string | null }
  | { status: "unsupported"; reason: string }
  | { status: "access_denied"; reason: string }
  | { status: "unknown"; reason: string };

export type ConnectionMode = "usb_wired" | "rf24_ghz" | "bluetooth" | "disconnected";
export type ConnectionState =
  | "disconnected"
  | "connected_read_only"
  | "connected_writable"
  | "faulted";

export type AulaModelVariant = "f87" | "f87_pro" | "f87_pro_v2";

export type HardwareIdentityStatus =
  | { kind: "unverified_candidate"; reason: string }
  | { kind: "verified"; variant: AulaModelVariant; firmware_version?: string | null };

export type StateOrigin = "verified_hardware" | "cached_local" | "default_template";
export type EvidenceTier =
  | "hardware_verified"
  | "software_capability"
  | "community_reported_unverified"
  | "revision_uncertain"
  | "unsupported";

export type AccessMode = "read_only" | "volatile_write" | "persistent_write";
export type ReactiveStreamMode = "off" | "music" | "telemetry";

export type AulaCapabilityId =
  | "device_discovery"
  | "hardware_identity"
  | "firmware_read"
  | "battery_read"
  | "rgb_effects"
  | "per_key_rgb"
  | "side_lighting"
  | "lighting_parameters"
  | "key_remapping"
  | "fn_layer_remap"
  | "macros"
  | "hardware_profiles"
  | "local_profiles"
  | "polling_rate_read"
  | "polling_rate_write"
  | "debounce_config"
  | "sleep_timer"
  | "power_management"
  | "config_import_export"
  | "verified_hardware_backup"
  | "music_reactive_lighting"
  | "telemetry_reactive_lighting"
  | "diagnostics_export";

export interface AulaCapabilityEntry {
  id: AulaCapabilityId;
  name: string;
  category: string;
  state: CapabilityState;
  access_mode: AccessMode;
  evidence_tier: EvidenceTier;
  notes: string;
}

export interface AulaChannelInfo {
  collection_tag: string;
  device_path: string;
  interface_number: number | null;
  usage_page: number;
  usage: number;
  input_bytes: number;
  output_bytes: number;
  feature_bytes: number;
  access_state: CapabilityState;
}

export interface DeviceOverview {
  connection_state: ConnectionState;
  connection_mode: ConnectionMode;
  identity_status: HardwareIdentityStatus;
  vid_pid: string | null;
  manufacturer: string | null;
  product: string | null;
  serial_number: string | null;
  container_id: string | null;
  polling_rate_hz: TelemetryValue<number>;
  firmware_version: TelemetryValue<string>;
  battery_percent: TelemetryValue<number>;
  battery_charging: TelemetryValue<boolean>;
  channels: AulaChannelInfo[];
  official_software_warning: string | null;
}

export interface RgbColor {
  r: number;
  g: number;
  b: number;
}

export type LightingEffect =
  | "off"
  | "static"
  | "breathing"
  | "rainbow_wave"
  | "neon_stream"
  | "spectrum_cycle"
  | "reactive_ripple"
  | "reactive_single"
  | "starlight"
  | "raindrop"
  | "snake"
  | "sine_wave"
  | "aurora"
  | "fireworks"
  | "vortex"
  | "tornado"
  | "music_reactive"
  | "custom_per_key";

export type LightingDirection =
  | "left_to_right"
  | "right_to_left"
  | "top_to_bottom"
  | "bottom_to_top";

export interface LightingConfig {
  effect: LightingEffect;
  brightness: number;
  speed: number;
  /** Kept only for local profile schema compatibility; the F87 Pro 128B block has no direction field. */
  direction: LightingDirection;
  primary_color: RgbColor;
  rainbow_mode: boolean;
}

export type SideLightMode = "off" | "static" | "breathing" | "flow" | "neon";

export interface SideLightConfig {
  mode: SideLightMode;
  brightness: number;
  speed: number;
  color: RgbColor;
}

export interface PerKeyColorEntry {
  key_id: string;
  color: RgbColor;
}

export type KeyLayer = "base" | "fn";

export type KeyAction =
  | { kind: "standard"; hid_usage: number }
  | { kind: "modifier_combo"; modifiers: number; hid_usage: number }
  | { kind: "consumer"; usage_id: number }
  | { kind: "mouse_button"; button: number }
  | { kind: "macro_ref"; macro_id: string }
  | { kind: "disabled" };

export interface KeyBinding {
  key_id: string;
  layer: KeyLayer;
  action: KeyAction;
}

export interface KeymapConfig {
  bindings: KeyBinding[];
}

export type MacroStep =
  | { kind: "key_down"; hid_usage: number }
  | { kind: "key_up"; hid_usage: number }
  | { kind: "delay_ms"; ms: number };

export type MacroRepeatMode =
  | { kind: "once" }
  | { kind: "count"; count: number }
  | { kind: "while_held" }
  | { kind: "toggle" };

export interface MacroDefinition {
  id: string;
  name: string;
  repeat_mode: MacroRepeatMode;
  steps: MacroStep[];
}

export interface PowerConfig {
  debounce_ms: number;
  sleep_timer_minutes: number;
  /** Kept only for local profile schema compatibility; the F87 Pro has no separate LED idle timer register. */
  led_off_minutes: number;
}

export interface AulaProfile {
  schema_version: number;
  id: string;
  name: string;
  state_origin: StateOrigin;
  lighting: LightingConfig;
  side_light: SideLightConfig;
  per_key: PerKeyColorEntry[];
  keymap: KeymapConfig;
  macros: MacroDefinition[];
  power: PowerConfig;
  updated_at_utc: string;
}

export interface KeyPosition {
  id: string;
  label: string;
  row: number;
  col: number;
  x: number;
  y: number;
  width: number;
  matrix_index: number;
  is_function_key: boolean;
  default_hid_usage: number;
}

export interface AuditEntry {
  timestamp_utc: string;
  command_name: string;
  dry_run: boolean;
  outcome: string;
  detail: string;
}

export interface AulaSessionInfo {
  session_id: number;
  started_at_utc: string;
  verified_at_utc?: string | null;
  identity_fingerprint?: string | null;
}

export interface AulaStateSnapshot {
  /** Monotonic backend state revision; older snapshots must be discarded. */
  revision: number;
  /** False until the first hardware discovery pass completed. */
  initialized: boolean;
  session?: AulaSessionInfo | null;
  overview: DeviceOverview;
  capabilities: AulaCapabilityEntry[];
  active_profile: AulaProfile;
  read_only_mode: boolean;
  reactive_mode: ReactiveStreamMode;
  last_verified_hardware_backup_id?: string | null;
  audit_log: AuditEntry[];
}

export interface AulaDiagnosticsBundle {
  schema_version: string;
  exported_at_utc: string;
  revision: number;
  session?: AulaSessionInfo | null;
  overview: DeviceOverview;
  capabilities: AulaCapabilityEntry[];
  active_profile_origin: StateOrigin;
  audit_log: AuditEntry[];
  notes: string[];
}

export type AulaCommand =
  | { kind: "refresh_device" }
  | { kind: "read_hardware_state" }
  | { kind: "read_firmware_info" }
  | { kind: "read_battery" }
  | { kind: "preview_lighting"; payload: LightingConfig }
  | { kind: "commit_lighting"; payload: LightingConfig }
  | { kind: "set_side_light"; payload: SideLightConfig }
  | { kind: "preview_per_key"; payload: PerKeyColorEntry[] }
  | { kind: "commit_per_key"; payload: PerKeyColorEntry[] }
  | { kind: "apply_keymap"; payload: KeymapConfig }
  | { kind: "apply_macro"; payload: MacroDefinition }
  | { kind: "set_power_config"; payload: PowerConfig }
  | { kind: "set_debounce"; payload: number }
  | { kind: "set_sleep_timer"; payload: number }
  | { kind: "set_polling_rate"; payload: number }
  | { kind: "set_reactive_mode"; payload: ReactiveStreamMode }
  | { kind: "create_verified_backup" }
  | { kind: "restore_verified_backup"; payload: { backup_id: string } };

export interface CommandRequest {
  command: AulaCommand;
  dry_run: boolean;
  confirm_persistent_write: boolean;
}

export type TransferStep =
  | {
      kind: "set_feature";
      collection_tag: string;
      report_id: number;
      length: number;
      classification: AccessMode;
      preview_hex: string;
    }
  | {
      kind: "get_feature";
      collection_tag: string;
      report_id: number;
      length: number;
    };

export interface CommandOutcome {
  executed: boolean;
  dry_run: boolean;
  state_origin: StateOrigin;
  message: string;
  planned_transfers: TransferStep[];
  flash_write_skipped_unchanged: boolean;
}

export interface AulaErrorDto {
  code: string;
  message: string;
  recoverable: boolean;
}
