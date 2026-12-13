//! Shared SystemCore application layer (composition root for Tauri desktop and CLI).
//!
//! Coordinates passive hardware discovery, Bluetooth Classic & LE onboarding,
//! deterministic protocol matching, centralized hardware safety policy,
//! local JSON persistence under `%LOCALAPPDATA%/SystemCore`, and sanitized diagnostics.

pub mod aula_bridge;
pub mod control;
pub mod diagnostics;
pub mod error;
pub mod lighting;
pub mod policy;
pub mod service;
mod shortcut;
mod software;
pub mod state;
pub mod storage;

pub use aula_bridge::AulaBridge;
#[cfg(windows)]
pub use control::WindowsHidTransportOpener;
pub use control::{HidTransportOpener, NoopHidTransportOpener};
pub use diagnostics::{
    PublicSanitizedDiagnostic, SanitizedCapabilityLine, build_sanitized_diagnostic,
};
pub use error::{AppError, AppErrorDto, AppResult};
pub use policy::CommandPolicyGate;
pub use service::{
    AppDiscoveryBackend, SystemCoreApp, WINDOWS_BT_SETTINGS_URI, WindowsAppDiscoveryBackend,
};
pub use state::{
    ActiveDeviceSession, AnalysisProgress, AppSnapshot, InspectionOutcomeSummary,
    PublicAudioEndpointState, PublicDeviceSummary, PublicLampArrayState, SessionConnectionState,
};
pub use storage::{
    AppHardwareBackup, DeviceBindingRecord, LegacyMigrationStatus, LocalAppStore,
    STORAGE_SCHEMA_VERSION, UserPreferences,
};
