//! Safe, evidence-based Rust control library for AULA F87 / F87 Pro keyboards.
//!
//! Reuses SystemCore's discovery, transport, protocol, and diagnostics crates while
//! keeping all Windows FFI `unsafe` code strictly isolated inside `system-platform-windows`.

pub mod capability;
pub mod command;
pub mod error;
pub mod layout;
pub mod model;
pub mod protocol;
pub mod reactive;
pub mod session;
pub mod storage;

pub use capability::{
    HARDWARE_VERIFIED_CAPABILITIES, HardwareVerificationContext, VerificationPolicy,
    VerifiedCapabilityEvidence, resolve_capabilities, resolve_capabilities_with_context,
};
pub use command::{AulaCommand, CommandOutcome, CommandRequest, validate_command};
pub use error::{AulaError, AulaErrorDto, AulaResult};
pub use layout::{
    KeyPosition, hardware_slot_for_key_id, key_id_for_hardware_slot, tkl_87_ansi_layout,
    valid_hardware_slots, valid_key_ids,
};
pub use model::{
    AccessMode, AuditEntry, AulaCapabilityEntry, AulaCapabilityId, AulaChannelInfo,
    AulaDiagnosticsBundle, AulaModelVariant, AulaProfile, AulaSessionInfo, AulaStateSnapshot,
    ConnectionMode, ConnectionState, DeviceOverview, EvidenceTier, HardwareBackupRecord,
    HardwareIdentityStatus, KeyAction, KeyBinding, KeyLayer, KeymapConfig, LightingConfig,
    LightingDirection, LightingEffect, MacroDefinition, MacroRepeatMode, MacroStep,
    PerKeyColorEntry, PowerConfig, ReactiveStreamMode, RgbColor, SideLightConfig, SideLightMode,
    StateOrigin,
};
pub use protocol::{
    AllowedOpcode, BLOCK_SIGNATURE, CUSTOM_PER_KEY_EFFECT_ID, F87_IDENTITY_FINGERPRINT,
    F87PRO_ALT_IDENTITY_FINGERPRINT, F87PRO_IDENTITY_FINGERPRINT, FEATURE_CMD_REPORT_ID,
    FEATURE_CMD_REPORT_LEN, FEATURE_DATA_REPORT_ID, FEATURE_DATA_REPORT_LEN, LED_BLOCK_LEN,
    LED_MASK, MACRO_TABLE_LEN, MATRIX_LAYER_LEN, PER_KEY_BLOCK_LEN, PER_KEY_COMPACT_LEN,
    PER_KEY_PLANE_LEN, ParsedLedBlock, RGB_PALETTE_LEN, SUPPORTED_LED_EFFECT_IDS,
    SUPPORTED_SLEEP_MINUTES, TransferStep, WIRED_LIVE_HEADER, WIRED_LIVE_MAX_KEYS, Wired520Codec,
    WiredReportFrame, build_plan_for_command, decode_wired_frame, effect_to_hw_id,
    encode_wired_frame, hw_id_to_effect, identify_model, parse_led_block, sum_checksum_u8,
};
pub use reactive::{render_music_reactive_entries, render_telemetry_reactive_entries};
pub use session::{
    AulaService, DiscoveryBackend, LocatedAulaDevice, TransportFactory, UsbDeviceMetadata,
    WindowsDiscoveryBackend, WindowsTransportFactory, WiredTargetScope, locate_aula_channels,
    locate_aula_channels_scoped,
};
pub use storage::{MAX_IMPORT_BYTES, PROFILE_SCHEMA_VERSION, ProfileStore};
