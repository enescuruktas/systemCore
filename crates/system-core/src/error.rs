use thiserror::Error;

/// Unified result alias for SystemCore operations.
pub type Result<T> = std::result::Result<T, SystemCoreError>;

/// Structured, layer-independent error hierarchy for SystemCore.
#[derive(Debug, Error)]
pub enum SystemCoreError {
    #[error("Invalid argument: {0}")]
    InvalidArgument(String),

    #[error("Device not found: {0}")]
    DeviceNotFound(String),

    #[error("Access denied to device or system resource: {0}")]
    AccessDenied(String),

    #[error("Capability '{capability}' is not supported: {reason}")]
    UnsupportedCapability { capability: String, reason: String },

    #[error("Hardware I/O timed out after {timeout_ms} ms: {context}")]
    Timeout { timeout_ms: u64, context: String },

    #[error("Device disconnected during operation: {0}")]
    Disconnected(String),

    #[error("Operation cancelled: {0}")]
    Cancelled(String),

    #[error("Protocol or descriptor parse error: {0}")]
    ProtocolError(String),

    #[error("Platform API error ({operation}): {detail}")]
    PlatformError { operation: String, detail: String },

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}
