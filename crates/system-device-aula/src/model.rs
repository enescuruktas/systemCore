use serde::{Deserialize, Serialize};
use system_core::{CapabilityState, TelemetryValue};

/// Active transport mode of the keyboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionMode {
    UsbWired,
    Rf24Ghz,
    Bluetooth,
    Disconnected,
}

/// Connection lifecycle state tracked by `AulaService`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionState {
    Disconnected,
    ConnectedReadOnly,
    ConnectedWritable,
    Faulted,
}

/// Known AULA F87 hardware variants.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AulaModelVariant {
    F87,
    F87Pro,
    F87ProV2,
}

/// Distinguishes shared VID:PID candidates from verified hardware revisions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum HardwareIdentityStatus {
    UnverifiedCandidate {
        reason: String,
    },
    Verified {
        variant: AulaModelVariant,
        firmware_version: Option<String>,
    },
}

/// Provenance of configuration values displayed in the UI or stored locally.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StateOrigin {
    VerifiedHardware,
    CachedLocal,
    DefaultTemplate,
}

/// Verification basis for a capability.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceTier {
    HardwareVerified,
    SoftwareCapability,
    CommunityReportedUnverified,
    RevisionUncertain,
    Unsupported,
}

/// Active real-time volatile `0x08` streaming mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReactiveStreamMode {
    #[default]
    Off,
    Music,
    Telemetry,
}

/// Write safety classification of a capability or command.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccessMode {
    ReadOnly,
    VolatileWrite,
    PersistentWrite,
}

/// Comprehensive capability identifiers for AULA F87 / F87 Pro management.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AulaCapabilityId {
    DeviceDiscovery,
    HardwareIdentity,
    FirmwareRead,
    BatteryRead,
    RgbEffects,
    PerKeyRgb,
    SideLighting,
    LightingParameters,
    KeyRemapping,
    FnLayerRemap,
    Macros,
    HardwareProfiles,
    LocalProfiles,
    PollingRateRead,
    PollingRateWrite,
    DebounceConfig,
    SleepTimer,
    PowerManagement,
    ConfigImportExport,
    VerifiedHardwareBackup,
    MusicReactiveLighting,
    TelemetryReactiveLighting,
    DiagnosticsExport,
}

/// Structured capability entry surfaced to UI and diagnostics.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AulaCapabilityEntry {
    pub id: AulaCapabilityId,
    pub name: String,
    pub category: String,
    pub state: CapabilityState,
    pub access_mode: AccessMode,
    pub evidence_tier: EvidenceTier,
    pub notes: String,
}

/// Windows HID collection metadata relevant to AULA vendor and standard channels.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AulaChannelInfo {
    pub collection_tag: String,
    pub device_path: String,
    pub interface_number: Option<i32>,
    pub usage_page: u16,
    pub usage: u16,
    pub input_bytes: u16,
    pub output_bytes: u16,
    pub feature_bytes: u16,
    pub access_state: CapabilityState,
}

/// Hardware overview snapshot without fabricated defaults.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceOverview {
    pub connection_state: ConnectionState,
    pub connection_mode: ConnectionMode,
    pub identity_status: HardwareIdentityStatus,
    pub vid_pid: Option<String>,
    pub manufacturer: Option<String>,
    pub product: Option<String>,
    pub serial_number: Option<String>,
    pub container_id: Option<String>,
    pub polling_rate_hz: TelemetryValue<u16>,
    pub firmware_version: TelemetryValue<String>,
    pub battery_percent: TelemetryValue<u8>,
    pub battery_charging: TelemetryValue<bool>,
    pub channels: Vec<AulaChannelInfo>,
    pub official_software_warning: Option<String>,
}

/// RGB color triplet (`0..=255`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RgbColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Default for RgbColor {
    fn default() -> Self {
        Self {
            r: 0,
            g: 200,
            b: 255,
        }
    }
}

/// Hardware lighting effect modes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LightingEffect {
    Off,
    Static,
    Breathing,
    RainbowWave,
    NeonStream,
    SpectrumCycle,
    ReactiveRipple,
    ReactiveSingle,
    Starlight,
    Raindrop,
    Snake,
    SineWave,
    Aurora,
    Fireworks,
    Vortex,
    Tornado,
    MusicReactive,
    CustomPerKey,
}

/// Lighting animation direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LightingDirection {
    LeftToRight,
    RightToLeft,
    TopToBottom,
    BottomToTop,
}

/// Global RGB lighting parameters.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LightingConfig {
    pub effect: LightingEffect,
    pub brightness: u8,
    pub speed: u8,
    pub direction: LightingDirection,
    pub primary_color: RgbColor,
    pub rainbow_mode: bool,
}

impl Default for LightingConfig {
    fn default() -> Self {
        Self {
            effect: LightingEffect::RainbowWave,
            brightness: 3,
            speed: 2,
            direction: LightingDirection::LeftToRight,
            primary_color: RgbColor::default(),
            rainbow_mode: true,
        }
    }
}

/// Side-strip RGB lighting mode (F87 Pro variants).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SideLightMode {
    Off,
    Static,
    Breathing,
    Flow,
    Neon,
}

/// Side-strip RGB configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SideLightConfig {
    pub mode: SideLightMode,
    pub brightness: u8,
    pub speed: u8,
    pub color: RgbColor,
}

impl Default for SideLightConfig {
    fn default() -> Self {
        Self {
            mode: SideLightMode::Flow,
            brightness: 3,
            speed: 2,
            color: RgbColor::default(),
        }
    }
}

/// Single key RGB override.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PerKeyColorEntry {
    pub key_id: String,
    pub color: RgbColor,
}

/// Keymap layer selector.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeyLayer {
    Base,
    Fn,
}

/// Typed key remapping action.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum KeyAction {
    Standard { hid_usage: u8 },
    ModifierCombo { modifiers: u8, hid_usage: u8 },
    Consumer { usage_id: u16 },
    MouseButton { button: u8 },
    MacroRef { macro_id: String },
    Disabled,
}

/// Binding of a physical key on a specific layer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyBinding {
    pub key_id: String,
    pub layer: KeyLayer,
    pub action: KeyAction,
}

/// Complete keymap draft/configuration.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeymapConfig {
    pub bindings: Vec<KeyBinding>,
}

/// Single step in a keyboard macro.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MacroStep {
    KeyDown { hid_usage: u8 },
    KeyUp { hid_usage: u8 },
    DelayMs { ms: u16 },
}

/// Macro repetition behavior.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "count", rename_all = "snake_case")]
pub enum MacroRepeatMode {
    Once,
    Count(u8),
    WhileHeld,
    Toggle,
}

/// Named macro sequence.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MacroDefinition {
    pub id: String,
    pub name: String,
    pub repeat_mode: MacroRepeatMode,
    pub steps: Vec<MacroStep>,
}

/// Debounce and power-saving configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PowerConfig {
    pub debounce_ms: u8,
    pub sleep_timer_minutes: u8,
    pub led_off_minutes: u8,
}

impl Default for PowerConfig {
    fn default() -> Self {
        Self {
            debounce_ms: 3,
            sleep_timer_minutes: 5,
            led_off_minutes: 5,
        }
    }
}

/// Versioned local profile capturing all user-authored keyboard preferences.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AulaProfile {
    pub schema_version: u32,
    pub id: String,
    pub name: String,
    pub state_origin: StateOrigin,
    pub lighting: LightingConfig,
    pub side_light: SideLightConfig,
    pub per_key: Vec<PerKeyColorEntry>,
    pub keymap: KeymapConfig,
    pub macros: Vec<MacroDefinition>,
    pub power: PowerConfig,
    pub updated_at_utc: String,
}

/// Hardware-read backup snapshot (strictly requires `StateOrigin::VerifiedHardware`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HardwareBackupRecord {
    pub schema_version: u32,
    pub id: String,
    pub created_at_utc: String,
    pub vid_pid: String,
    pub firmware_version: Option<String>,
    pub raw_pages_hex: Vec<String>,
    pub origin: StateOrigin,
}

impl HardwareBackupRecord {
    /// Constructs a verified hardware backup, rejecting cached or template origins.
    pub fn from_verified_pages(
        id: impl Into<String>,
        created_at_utc: impl Into<String>,
        vid_pid: impl Into<String>,
        firmware_version: Option<String>,
        raw_pages_hex: Vec<String>,
        origin: StateOrigin,
    ) -> crate::error::AulaResult<Self> {
        if origin != StateOrigin::VerifiedHardware {
            return Err(crate::error::AulaError::BackupRequired(
                "Cached or template state cannot be stored as a verified hardware backup"
                    .to_string(),
            ));
        }
        if raw_pages_hex.is_empty() {
            return Err(crate::error::AulaError::BackupRequired(
                "Cannot create hardware backup with empty register/flash pages".to_string(),
            ));
        }
        Ok(Self {
            schema_version: 1,
            id: id.into(),
            created_at_utc: created_at_utc.into(),
            vid_pid: vid_pid.into(),
            firmware_version,
            raw_pages_hex,
            origin,
        })
    }
}

/// Bounded command execution audit log record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditEntry {
    pub timestamp_utc: String,
    pub command_name: String,
    pub dry_run: bool,
    pub outcome: String,
    pub detail: String,
}

/// Per-connection hardware session. A new session starts whenever a keyboard is connected,
/// replaced, or re-enumerated, and ends on disconnection; verified identity never outlives it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AulaSessionInfo {
    pub session_id: u64,
    pub started_at_utc: String,
    /// Set only after a real `0x82` fingerprint readback succeeded in this session.
    pub verified_at_utc: Option<String>,
    pub identity_fingerprint: Option<String>,
}

/// Snapshot returned to desktop UI on initial load and hotplug/state updates.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AulaStateSnapshot {
    /// Monotonic state revision; the UI discards snapshots older than the one it already shows.
    pub revision: u64,
    /// `false` until the first hardware discovery pass has completed.
    pub initialized: bool,
    pub session: Option<AulaSessionInfo>,
    pub overview: DeviceOverview,
    pub capabilities: Vec<AulaCapabilityEntry>,
    pub active_profile: AulaProfile,
    pub read_only_mode: bool,
    pub reactive_mode: ReactiveStreamMode,
    pub last_verified_hardware_backup_id: Option<String>,
    pub audit_log: Vec<AuditEntry>,
}

/// Redacted diagnostics export bundle for troubleshooting.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AulaDiagnosticsBundle {
    pub schema_version: String,
    pub exported_at_utc: String,
    pub revision: u64,
    pub session: Option<AulaSessionInfo>,
    pub overview: DeviceOverview,
    pub capabilities: Vec<AulaCapabilityEntry>,
    pub active_profile_origin: StateOrigin,
    pub audit_log: Vec<AuditEntry>,
    pub notes: Vec<String>,
}
