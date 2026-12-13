use serde::{Deserialize, Serialize};
use system_core::SystemCoreError;
use thiserror::Error;

/// Unified result alias for AULA keyboard controller operations.
pub type AulaResult<T> = std::result::Result<T, AulaError>;

/// Structured, recoverable error hierarchy for `system-device-aula`.
#[derive(Debug, Error)]
pub enum AulaError {
    #[error("No AULA F87/F87 Pro candidate keyboard detected: {0}")]
    DeviceNotFound(String),

    #[error("Multiple AULA/SinoWealth candidate keyboards detected: {0}")]
    AmbiguousDevice(String),

    #[error("Operation unsupported in current connection mode: {0}")]
    UnsupportedInCurrentMode(String),

    #[error("Capability '{capability}' is not hardware-verified: {reason}")]
    CapabilityNotVerified { capability: String, reason: String },

    #[error("Session is in read-only mode; enable write mode explicitly before '{0}'")]
    ReadOnlySession(String),

    #[error("Persistent flash write requires explicit user confirmation for '{0}'")]
    WriteAuthorizationRequired(String),

    #[error("Cannot create or restore a hardware backup without verified hardware state: {0}")]
    BackupRequired(String),

    #[error("Validation failed: {0}")]
    ValidationError(String),

    #[error("Protocol framing error: {0}")]
    ProtocolError(String),

    #[error("Forbidden command blocked by safety allowlist: {0}")]
    ForbiddenCommand(String),

    #[error("Hardware transport is busy: {0}")]
    TransportBusy(String),

    #[error("OS/Driver denied access: {0}")]
    AccessDenied(String),

    #[error("Keyboard disconnected during operation: {0}")]
    Disconnected(String),

    #[error("Hardware I/O timed out: {0}")]
    Timeout(String),

    #[error("Operation cancelled: {0}")]
    Cancelled(String),

    #[error("Local storage error: {0}")]
    StorageError(String),

    #[error(transparent)]
    Core(#[from] SystemCoreError),
}

impl AulaError {
    /// Stable machine-readable error code for Tauri IPC and diagnostics.
    pub fn code(&self) -> &'static str {
        match self {
            Self::DeviceNotFound(_) => "device_not_found",
            Self::AmbiguousDevice(_) => "ambiguous_device",
            Self::UnsupportedInCurrentMode(_) => "unsupported_in_current_mode",
            Self::CapabilityNotVerified { .. } => "capability_not_verified",
            Self::ReadOnlySession(_) => "read_only_session",
            Self::WriteAuthorizationRequired(_) => "write_authorization_required",
            Self::BackupRequired(_) => "backup_required",
            Self::ValidationError(_) => "validation_error",
            Self::ProtocolError(_) => "protocol_error",
            Self::ForbiddenCommand(_) => "forbidden_command",
            Self::TransportBusy(_) => "transport_busy",
            Self::AccessDenied(_) => "access_denied",
            Self::Disconnected(_) => "disconnected",
            Self::Timeout(_) => "timeout",
            Self::Cancelled(_) => "cancelled",
            Self::StorageError(_) => "storage_error",
            Self::Core(err) => match err {
                SystemCoreError::AccessDenied(_) => "access_denied",
                SystemCoreError::Disconnected(_) => "disconnected",
                SystemCoreError::Timeout { .. } => "timeout",
                SystemCoreError::Cancelled(_) => "cancelled",
                SystemCoreError::DeviceNotFound(_) => "device_not_found",
                SystemCoreError::InvalidArgument(_) => "validation_error",
                SystemCoreError::ProtocolError(_) => "protocol_error",
                SystemCoreError::UnsupportedCapability { .. } => "capability_not_verified",
                SystemCoreError::PlatformError { .. } => "platform_error",
                SystemCoreError::Io(_) => "io_error",
            },
        }
    }

    pub fn is_recoverable(&self) -> bool {
        !matches!(self, Self::ForbiddenCommand(_))
    }

    pub fn to_dto(&self) -> AulaErrorDto {
        AulaErrorDto {
            code: self.code().to_string(),
            message: self.to_string(),
            recoverable: self.is_recoverable(),
        }
    }
}

/// Serializable error DTO exposed across IPC boundaries.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AulaErrorDto {
    pub code: String,
    pub message: String,
    pub recoverable: bool,
}
