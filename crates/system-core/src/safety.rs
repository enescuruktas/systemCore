use crate::capability::{Capability, CapabilityState};
use crate::transport::{OperationClass, PhysicalTransport, VerificationState};
use serde::{Deserialize, Serialize};
use std::time::{SystemTime, UNIX_EPOCH};

/// Scope and persistence effect of a capability or hardware action.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum EffectScope {
    #[default]
    ReadOnly,
    Temporary,
    Persistent,
    SoftwareOnly,
}

/// Current UTC Unix timestamp in milliseconds for approval token TTL checks.
#[must_use]
pub fn current_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Monotonic session generation counter. Incremented whenever the active target,
/// transport, connection state, or hardware session changes.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
pub struct SessionGeneration(pub u64);

impl SessionGeneration {
    #[must_use]
    pub const fn next(self) -> Self {
        Self(self.0.saturating_add(1))
    }
}

/// Single-use write approval token bound to a specific physical target, endpoint,
/// transport, provider, session generation, state revision, and canonical plan hash.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WriteApprovalToken {
    pub target_id: String,
    #[serde(default)]
    pub endpoint_id: Option<String>,
    pub transport: PhysicalTransport,
    #[serde(default)]
    pub provider_id: String,
    pub generation: SessionGeneration,
    pub expected_revision: u64,
    pub plan_hash: String,
    #[serde(default)]
    pub issued_at_unix_ms: u64,
    #[serde(default)]
    pub expires_at_unix_ms: u64,
}

/// Complete, session-bound, operation-specific capability decision returned by the shared application layer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CapabilityDecision {
    pub capability: Capability,
    pub state: CapabilityState,
    pub verification: VerificationState,
    pub allowed_operations: Vec<OperationClass>,
    pub reason_code: String,
    pub session_generation: SessionGeneration,
    #[serde(default)]
    pub provider_id: String,
    #[serde(default)]
    pub endpoint_id: Option<String>,
    #[serde(default)]
    pub effect_scope: EffectScope,
    #[serde(default)]
    pub support_mode_hint: Option<String>,
}

/// Explicit machine-readable denial reasons enforced by the Rust policy gate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PolicyDenialReason {
    WrongTarget,
    WrongTransport,
    StaleGeneration,
    StaleRevision,
    UnknownProtocol,
    UnverifiedOperation,
    ReadOnlyLocked,
    WriteApprovalMissing,
    WriteApprovalMismatch,
    WriteApprovalExpired,
    WriteApprovalReused,
    DryRunViolation,
    ChannelBusy,
    ForbiddenOperation,
    AmbiguousPhysicalTarget,
    ParameterOutOfRange,
}
