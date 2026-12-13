//! Extensible device and vendor profile registry.
//!
//! Adding support for a new hardware device requires only implementing
//! `system_core::DeviceProfile` and registering it in `DeviceRegistry`.

pub mod analyzer;
pub mod aula_f87;
pub mod gamepower_ultima;
pub mod hidpp20;
pub mod matcher;
pub mod profile_schema;
pub mod registry;

pub use analyzer::{AnalysisReport, ProtocolAnalyzer, StandardObservationDiff};
pub use aula_f87::AulaKeyboardProfile;
pub use gamepower_ultima::GamepowerUltimaProfile;
pub use hidpp20::{
    HidppBoltSlotSummary, HidppClient, HidppControlEntry, HidppDeviceState, HidppDpiState,
    HidppFnLockState, HidppHostEntry, HidppOsPlatformEntry,
};
pub use matcher::ProtocolCatalog;
pub use profile_schema::{
    MAX_PROFILE_JSON_BYTES, MAX_PROFILE_JSON_DEPTH, ProfileExclusion, ProfileLimits,
    ProfileMatchRules, ProfileUiHints, ProtocolProfile, SUPPORTED_PROFILE_SCHEMA_VERSION,
    SUPPORTED_PROFILE_SCHEMA_VERSIONS, StandardReadKind, UNSIGNED_SAFE_ADAPTER_IDS,
    parse_and_validate_profile_json, validate_profile,
};
pub use registry::DeviceRegistry;
