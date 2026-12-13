use crate::device::DescriptorSource;
use crate::safety::{CapabilityDecision, EffectScope, SessionGeneration, WriteApprovalToken};
use crate::traits::HidReportKind;
use crate::transport::{DeviceCategory, EndpointAccessState, InterfaceKind, PhysicalTransport};
use serde::{Deserialize, Serialize};

/// Evidence tier separating catalog discovery from active session verification.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum ProtocolEvidenceLevel {
    #[default]
    Unknown,
    Candidate,
    Matched,
    Verified,
}

/// Per-report direction, ID, and payload vs Windows buffer size.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HidReportEntry {
    pub direction: HidReportKind,
    pub report_id: u8,
    pub payload_bytes: u16,
    pub buffer_bytes: u16,
}

/// Preserved GATT service-to-characteristic relationship in a device fingerprint.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GattServiceFingerprint {
    pub service_uuid: String,
    pub characteristic_uuids: Vec<String>,
    pub is_standard: bool,
}

/// Normalized HID interface signature used for deterministic protocol matching.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HidReportSignature {
    pub usage_page: u16,
    pub usage: u16,
    pub interface_number: Option<i32>,
    pub input_len: u16,
    pub output_len: u16,
    pub feature_len: u16,
    pub report_ids: Vec<u8>,
    #[serde(default)]
    pub report_entries: Vec<HidReportEntry>,
    #[serde(default)]
    pub access_state: Option<EndpointAccessState>,
    pub descriptor_source: Option<DescriptorSource>,
    pub descriptor_sha256: Option<String>,
}

/// Transport-aware, privacy-sanitized device fingerprint.
///
/// Must NEVER contain Bluetooth MAC addresses, physical serial numbers, OS paths,
/// container IDs, or user-specific identifiers.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceFingerprint {
    pub schema_version: String,
    pub transport: PhysicalTransport,
    pub interfaces: Vec<InterfaceKind>,
    pub category: DeviceCategory,
    pub vid: Option<u16>,
    pub pid: Option<u16>,
    pub manufacturer: Option<String>,
    pub model: Option<String>,
    pub hardware_revision: Option<String>,
    pub firmware_revision: Option<String>,
    pub hid_signatures: Vec<HidReportSignature>,
    #[serde(default)]
    pub gatt_services: Vec<GattServiceFingerprint>,
    pub gatt_service_uuids: Vec<String>,
    pub gatt_characteristic_uuids: Vec<String>,
    #[serde(default)]
    pub receiver_slot: Option<u8>,
    /// Advisory hint ONLY; never sufficient to match a protocol on its own.
    pub name_hint: Option<String>,
}

/// Machine-readable reason codes explaining why a profile matched, partially matched, or failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MatchReasonCode {
    TransportMatched,
    WrongTransport,
    InterfaceMatched,
    MissingRequiredEvidence,
    ConflictingEvidence,
    ExclusionMatched,
    VidPidMatched,
    HidSignatureMatched,
    GattSignatureMatched,
    DescriptorHashMatched,
    NameHintOnly,
    AmbiguousTie,
}

/// Individual candidate evaluation produced by the deterministic protocol matcher.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProtocolMatchCandidate {
    pub profile_id: String,
    pub display_name: String,
    pub adapter_id: String,
    pub level: ProtocolEvidenceLevel,
    pub score: u32,
    pub matched_evidence: Vec<String>,
    pub missing_evidence: Vec<String>,
    pub reason_codes: Vec<MatchReasonCode>,
}

/// Aggregated deterministic protocol matching result.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProtocolMatchResult {
    pub level: ProtocolEvidenceLevel,
    pub selected_profile_id: Option<String>,
    pub selected_adapter_id: Option<String>,
    pub ambiguous: bool,
    pub candidates: Vec<ProtocolMatchCandidate>,
    pub summary: String,
}

/// Typed high-level adapter intent (never raw arbitrary packet bytes).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AdapterActionKind {
    ReadStandardTelemetry,
    ReadIdentity,
    ReadHardwareState,
    ApplyLighting,
    ApplyKeymap,
    ApplyMacro,
    ApplyPowerSettings,
}

/// Planned adapter transfer summary for dry-run inspection and approval binding.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdapterPlan {
    pub adapter_id: String,
    pub action: AdapterActionKind,
    pub summary: String,
    pub plan_hash: String,
    pub persistent: bool,
    pub step_count: usize,
}

/// Single step in a keyboard macro.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MacroStep {
    KeyDown { hid_usage: u8 },
    KeyUp { hid_usage: u8 },
    DelayMs { ms: u16 },
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SoftwareAction {
    #[default]
    Power,
    Launch {
        program: usize,
    },
    Macro {
        steps: Vec<MacroStep>,
        repeat: u8,
    },
    /// Chooses the action at key-press time from the foreground application.
    ByApp {
        rules: Vec<AppRule>,
        fallback: Option<Box<SoftwareAction>>,
    },
}
/// Application-specific action rule; `exe` is a bare executable name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppRule {
    pub exe: String,
    pub action: Box<SoftwareAction>,
}
/// Typed hardware action requests routed through `SystemCoreApp` -> `CommandPolicyGate`.
/// Never exposes arbitrary raw packet bytes through frontend IPC.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum HardwareActionRequest {
    AudioReadState {
        endpoint_key: String,
    },
    AudioSetVolume {
        endpoint_key: String,
        volume_scalar: f32,
    },
    AudioSetMute {
        endpoint_key: String,
        muted: bool,
    },
    LampReadState,
    LampSetStaticColor {
        r: u8,
        g: u8,
        b: u8,
        brightness: f32,
    },
    LampSetEffect {
        effect: String,
        r: u8,
        g: u8,
        b: u8,
        brightness: f32,
        speed: u8,
    },
    LampSetAudioReactive {
        enabled: bool,
        r: u8,
        g: u8,
        b: u8,
        brightness: f32,
    },
    LampStop,
    KeyboardLighting {
        effect: u8,
        brightness: u8,
        speed: u8,
        model_confirmed: bool,
    },
    KeyboardSleep {
        minutes: u8,
        model_confirmed: bool,
    },
    KeyboardDebounce {
        milliseconds: u8,
        model_confirmed: bool,
    },
    HidppInspectDevice {
        slot_index: Option<u8>,
    },
    HidppSetFnLock {
        host_index: u8,
        fn_inverted: bool,
        persistent: bool,
    },
    HidppSwitchHost {
        host_index: u8,
    },
    HidppSetOsLayout {
        host_index: u8,
        os_platform_index: u8,
    },
    HidppSetDisabledKeys {
        disabled_mask: u8,
    },
    HidppSetShortcutDiversion {
        control_id: u16,
        divert: bool,
        remap_control_id: Option<u16>,
        #[serde(default)]
        action: SoftwareAction,
    },
    HidppResetModifiedSettings,
    HidppSetMouseDpi {
        sensor_index: u8,
        dpi: u16,
    },
}

/// Canonical, target- and generation-bound execution plan produced by Rust before hardware I/O.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HardwareActionPlan {
    pub plan_id: String,
    pub target_id: String,
    pub endpoint_id: Option<String>,
    pub transport: PhysicalTransport,
    pub provider_id: String,
    pub generation: SessionGeneration,
    pub expected_revision: u64,
    pub action_summary: String,
    pub effect_scope: EffectScope,
    pub plan_hash: String,
    pub approval_token: Option<WriteApprovalToken>,
    pub requires_explicit_confirmation: bool,
}

/// Structured result of an executed or dry-run hardware action.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HardwareActionOutcome {
    pub success: bool,
    pub provider_id: String,
    pub effect_scope: EffectScope,
    pub verified_readback: bool,
    pub message: String,
    pub recovery_hint: Option<String>,
    pub dry_run: bool,
}

/// Compiled device-specific protocol semantics boundary.
///
/// Adapters evaluate observed capabilities and build safe typed plans without
/// holding OS window handles, file-system privileges, or unrestricted transports.
pub trait DeviceAdapter: Send + Sync {
    fn adapter_id(&self) -> &'static str;
    fn supported_transports(&self) -> &'static [PhysicalTransport];
    fn supports_standard_reads(&self) -> bool {
        true
    }
    fn evaluate_capabilities(
        &self,
        fingerprint: &DeviceFingerprint,
        session_generation: crate::safety::SessionGeneration,
    ) -> Vec<CapabilityDecision>;
    fn plan_action(&self, action: AdapterActionKind) -> crate::error::Result<AdapterPlan>;
}
