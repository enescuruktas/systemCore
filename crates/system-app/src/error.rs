use serde::{Deserialize, Serialize};
use system_core::{PolicyDenialReason, SystemCoreError};
use system_device_aula::AulaError;
use thiserror::Error;

pub type AppResult<T> = std::result::Result<T, AppError>;

#[derive(Debug, Error)]
pub enum AppError {
    #[error("Invalid request: {0}")]
    InvalidRequest(String),

    #[error("Device not found: {0}")]
    DeviceNotFound(String),

    #[error("Policy denied ({reason:?}): {detail}")]
    PolicyDenied {
        reason: PolicyDenialReason,
        detail: String,
    },

    #[error("Storage error: {0}")]
    Storage(String),

    #[error("Cancelled: {0}")]
    Cancelled(String),

    #[error("Timeout: {0}")]
    Timeout(String),

    #[error("Hardware/platform error: {0}")]
    Platform(String),

    #[error("AULA device error: {0}")]
    Aula(#[from] AulaError),
}

impl From<SystemCoreError> for AppError {
    fn from(value: SystemCoreError) -> Self {
        match value {
            SystemCoreError::InvalidArgument(m) | SystemCoreError::ProtocolError(m) => {
                Self::InvalidRequest(m)
            }
            SystemCoreError::DeviceNotFound(m) => Self::DeviceNotFound(m),
            SystemCoreError::AccessDenied(m) => Self::PolicyDenied {
                reason: PolicyDenialReason::ForbiddenOperation,
                detail: m,
            },
            SystemCoreError::UnsupportedCapability { capability, reason } => Self::PolicyDenied {
                reason: PolicyDenialReason::UnverifiedOperation,
                detail: format!("{capability}: {reason}"),
            },
            SystemCoreError::Timeout {
                timeout_ms,
                context,
            } => Self::Timeout(format!("{context} ({timeout_ms} ms)")),
            SystemCoreError::Cancelled(m) => Self::Cancelled(m),
            SystemCoreError::Disconnected(m) => Self::DeviceNotFound(m),
            SystemCoreError::PlatformError { operation, detail } => {
                Self::Platform(format!("{operation}: {detail}"))
            }
            SystemCoreError::Io(e) => Self::Storage(e.to_string()),
        }
    }
}

/// Sanitized IPC-safe error DTO (never exposes raw OS device paths or private identifiers).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppErrorDto {
    pub code: String,
    pub message: String,
    pub recoverable: bool,
}

impl AppError {
    pub fn to_dto(&self) -> AppErrorDto {
        match self {
            Self::InvalidRequest(msg) => AppErrorDto {
                code: "invalid_request".to_string(),
                message: msg.clone(),
                recoverable: true,
            },
            Self::DeviceNotFound(msg) => AppErrorDto {
                code: "device_not_found".to_string(),
                message: msg.clone(),
                recoverable: true,
            },
            Self::PolicyDenied { reason, detail } => AppErrorDto {
                code: format!("policy_{reason:?}").to_ascii_lowercase(),
                message: detail.clone(),
                recoverable: true,
            },
            Self::Storage(msg) => AppErrorDto {
                code: "storage_error".to_string(),
                message: msg.clone(),
                recoverable: true,
            },
            Self::Cancelled(msg) => AppErrorDto {
                code: "cancelled".to_string(),
                message: msg.clone(),
                recoverable: true,
            },
            Self::Timeout(msg) => AppErrorDto {
                code: "timeout".to_string(),
                message: msg.clone(),
                recoverable: true,
            },
            Self::Platform(msg) => AppErrorDto {
                code: "platform_error".to_string(),
                message: msg.clone(),
                recoverable: true,
            },
            Self::Aula(err) => {
                let dto = err.to_dto();
                AppErrorDto {
                    code: dto.code,
                    message: dto.message,
                    recoverable: dto.recoverable,
                }
            }
        }
    }
}
