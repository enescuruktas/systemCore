use crate::error::{AppError, AppResult};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use system_core::{
    OperationClass, PhysicalTransport, PolicyDenialReason, ProtocolEvidenceLevel,
    SessionGeneration, WriteApprovalToken, current_unix_ms, sha256_hex,
};

const WRITE_APPROVAL_TTL_MS: u64 = 120_000;
const MAX_CONSUMED_PLAN_HASHES: usize = 32;

/// Centralized Rust hardware authorization gate.
///
/// Enforces:
/// - Target, transport, generation, and revision binding
/// - Automatic lock reset on target/session/transport changes
/// - Zero vendor writes on unknown or unverified protocols
/// - Single-use `WriteApprovalToken` consumption for persistent writes
/// - Channel busy protection after unresolved timeouts
/// - Zero hardware transfers during dry-run planning
pub struct CommandPolicyGate {
    generation: SessionGeneration,
    active_target_id: Option<String>,
    active_transport: Option<PhysicalTransport>,
    read_only_mode: bool,
    pending_write_approval: Option<WriteApprovalToken>,
    consumed_plan_hashes: Vec<String>,
    channel_busy: Arc<AtomicBool>,
    cancel_flag: Arc<AtomicBool>,
}

impl Default for CommandPolicyGate {
    fn default() -> Self {
        Self::new()
    }
}

impl CommandPolicyGate {
    pub fn new() -> Self {
        Self {
            generation: SessionGeneration(1),
            active_target_id: None,
            active_transport: None,
            read_only_mode: true,
            pending_write_approval: None,
            consumed_plan_hashes: Vec::new(),
            channel_busy: Arc::new(AtomicBool::new(false)),
            cancel_flag: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn invalidate_pending_approvals(&mut self) {
        self.pending_write_approval = None;
    }

    pub fn generation(&self) -> SessionGeneration {
        self.generation
    }

    pub fn read_only_mode(&self) -> bool {
        self.read_only_mode
    }

    pub fn cancel_flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.cancel_flag)
    }

    pub fn channel_busy_flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.channel_busy)
    }

    /// Resets write authorization, clears pending approval tokens, and bumps
    /// `SessionGeneration` whenever the target, transport, or connection changes.
    pub fn on_target_or_session_change(
        &mut self,
        target_id: Option<String>,
        transport: Option<PhysicalTransport>,
    ) -> SessionGeneration {
        self.cancel_flag.store(true, Ordering::SeqCst);
        self.generation = self.generation.next();
        self.active_target_id = target_id;
        self.active_transport = transport;
        self.read_only_mode = true;
        self.pending_write_approval = None;
        self.cancel_flag.store(false, Ordering::SeqCst);
        self.generation
    }

    pub fn set_read_only_mode(
        &mut self,
        read_only: bool,
        expected_generation: SessionGeneration,
    ) -> AppResult<()> {
        if expected_generation != self.generation {
            return Err(AppError::PolicyDenied {
                reason: PolicyDenialReason::StaleGeneration,
                detail: format!(
                    "Stale session generation {} (active {})",
                    expected_generation.0, self.generation.0
                ),
            });
        }
        if read_only {
            self.pending_write_approval = None;
        }
        self.read_only_mode = read_only;
        Ok(())
    }

    /// Issues a single-use `WriteApprovalToken` bound to the current target, endpoint,
    /// transport, provider, generation, revision, and canonical operation plan hash.
    pub fn stage_write_approval(
        &mut self,
        expected_revision: u64,
        plan_summary: &str,
    ) -> AppResult<WriteApprovalToken> {
        self.stage_write_approval_bound(None, "unknown", expected_revision, plan_summary)
    }

    /// Issues a single-use, time-bounded `WriteApprovalToken` bound to an exact physical endpoint and provider.
    pub fn stage_write_approval_bound(
        &mut self,
        endpoint_id: Option<String>,
        provider_id: &str,
        expected_revision: u64,
        canonical_plan_payload: &str,
    ) -> AppResult<WriteApprovalToken> {
        let target_id = self
            .active_target_id
            .clone()
            .ok_or_else(|| AppError::PolicyDenied {
                reason: PolicyDenialReason::WrongTarget,
                detail: "No active target selected".to_string(),
            })?;
        let transport = self
            .active_transport
            .ok_or_else(|| AppError::PolicyDenied {
                reason: PolicyDenialReason::WrongTransport,
                detail: "No active transport selected".to_string(),
            })?;
        let issued_at = current_unix_ms();
        let token = WriteApprovalToken {
            target_id,
            endpoint_id,
            transport,
            provider_id: provider_id.to_string(),
            generation: self.generation,
            expected_revision,
            plan_hash: sha256_hex(canonical_plan_payload.as_bytes()),
            issued_at_unix_ms: issued_at,
            expires_at_unix_ms: issued_at.saturating_add(WRITE_APPROVAL_TTL_MS),
        };
        self.pending_write_approval = Some(token.clone());
        Ok(token)
    }

    /// Authorizes an operation before any hardware I/O is attempted.
    #[allow(clippy::too_many_arguments)]
    pub fn authorize_operation(
        &mut self,
        target_id: &str,
        transport: PhysicalTransport,
        request_generation: SessionGeneration,
        evidence_level: ProtocolEvidenceLevel,
        ambiguous_physical_target: bool,
        op_class: OperationClass,
        dry_run: bool,
        confirm_persistent_write: bool,
    ) -> AppResult<()> {
        if self.active_target_id.as_deref() != Some(target_id) {
            return Err(AppError::PolicyDenied {
                reason: PolicyDenialReason::WrongTarget,
                detail: "Operation target does not match active selected device".to_string(),
            });
        }
        if self.active_transport != Some(transport) {
            return Err(AppError::PolicyDenied {
                reason: PolicyDenialReason::WrongTransport,
                detail: "Operation transport does not match active session transport".to_string(),
            });
        }
        if request_generation != self.generation {
            return Err(AppError::PolicyDenied {
                reason: PolicyDenialReason::StaleGeneration,
                detail: format!(
                    "Rejected stale generation {} (current {})",
                    request_generation.0, self.generation.0
                ),
            });
        }

        if dry_run {
            // Dry runs are permitted without mutating hardware or requiring write unlock.
            return Ok(());
        }

        if self.channel_busy.load(Ordering::Acquire) {
            return Err(AppError::PolicyDenied {
                reason: PolicyDenialReason::ChannelBusy,
                detail: "Previous hardware operation still owns the channel after timeout"
                    .to_string(),
            });
        }

        match op_class {
            OperationClass::PassiveDiscovery | OperationClass::StandardReadOnly => Ok(()),
            OperationClass::VerifiedActiveQuery => {
                if evidence_level < ProtocolEvidenceLevel::Matched {
                    return Err(AppError::PolicyDenied {
                        reason: PolicyDenialReason::UnknownProtocol,
                        detail: "Active protocol query blocked on unmatched/unknown device"
                            .to_string(),
                    });
                }
                Ok(())
            }
            OperationClass::TemporaryWrite | OperationClass::PersistentWrite => {
                if ambiguous_physical_target {
                    return Err(AppError::PolicyDenied {
                        reason: PolicyDenialReason::AmbiguousPhysicalTarget,
                        detail: "Physical target is ambiguous among identical devices; writes remain locked".to_string(),
                    });
                }
                if evidence_level != ProtocolEvidenceLevel::Verified {
                    return Err(AppError::PolicyDenied {
                        reason: PolicyDenialReason::UnverifiedOperation,
                        detail: "Hardware writes require session-verified protocol evidence"
                            .to_string(),
                    });
                }
                if self.read_only_mode {
                    return Err(AppError::PolicyDenied {
                        reason: PolicyDenialReason::ReadOnlyLocked,
                        detail: "Session is in read-only mode; unlock writes first".to_string(),
                    });
                }
                if op_class == OperationClass::PersistentWrite {
                    if !confirm_persistent_write {
                        return Err(AppError::PolicyDenied {
                            reason: PolicyDenialReason::WriteApprovalMissing,
                            detail: "Persistent hardware write requires explicit user confirmation"
                                .to_string(),
                        });
                    }
                    let token = self.pending_write_approval.take().ok_or_else(|| {
                        AppError::PolicyDenied {
                            reason: PolicyDenialReason::WriteApprovalMissing,
                            detail: "No staged write approval token; generate a preview plan first"
                                .to_string(),
                        }
                    })?;
                    if token.expires_at_unix_ms > 0 && current_unix_ms() > token.expires_at_unix_ms
                    {
                        return Err(AppError::PolicyDenied {
                            reason: PolicyDenialReason::WriteApprovalExpired,
                            detail: "Staged write approval token has expired".to_string(),
                        });
                    }
                    if self.consumed_plan_hashes.contains(&token.plan_hash) {
                        return Err(AppError::PolicyDenied {
                            reason: PolicyDenialReason::WriteApprovalReused,
                            detail: "Write approval token was already consumed".to_string(),
                        });
                    }
                    if token.target_id != target_id
                        || token.transport != transport
                        || token.generation != self.generation
                    {
                        return Err(AppError::PolicyDenied {
                            reason: PolicyDenialReason::WriteApprovalMismatch,
                            detail: "Staged write approval token does not match current session"
                                .to_string(),
                        });
                    }
                    self.record_consumed_plan(token.plan_hash);
                }
                Ok(())
            }
        }
    }

    /// Authorizes a typed `HardwareActionPlan` with strict target, endpoint, provider,
    /// generation, revision, TTL, and single-use canonical plan hash verification.
    #[allow(clippy::too_many_arguments)]
    pub fn authorize_planned_action(
        &mut self,
        target_id: &str,
        endpoint_id: Option<&str>,
        transport: PhysicalTransport,
        provider_id: &str,
        request_generation: SessionGeneration,
        current_revision: u64,
        expected_revision: u64,
        plan_hash: &str,
        evidence_level: ProtocolEvidenceLevel,
        ambiguous_physical_target: bool,
        op_class: OperationClass,
        dry_run: bool,
        provided_token: Option<&WriteApprovalToken>,
    ) -> AppResult<()> {
        if self.active_target_id.as_deref() != Some(target_id) {
            return Err(AppError::PolicyDenied {
                reason: PolicyDenialReason::WrongTarget,
                detail: "Operation target does not match active selected device".to_string(),
            });
        }
        if self.active_transport != Some(transport) {
            return Err(AppError::PolicyDenied {
                reason: PolicyDenialReason::WrongTransport,
                detail: "Operation transport does not match active session transport".to_string(),
            });
        }
        if request_generation != self.generation {
            return Err(AppError::PolicyDenied {
                reason: PolicyDenialReason::StaleGeneration,
                detail: format!(
                    "Rejected stale generation {} (current {})",
                    request_generation.0, self.generation.0
                ),
            });
        }
        if dry_run {
            return Ok(());
        }
        if self.channel_busy.load(Ordering::Acquire) {
            return Err(AppError::PolicyDenied {
                reason: PolicyDenialReason::ChannelBusy,
                detail: "Previous hardware operation still owns the channel".to_string(),
            });
        }
        if op_class == OperationClass::StandardReadOnly {
            return Ok(());
        }
        if op_class == OperationClass::VerifiedActiveQuery {
            if evidence_level < ProtocolEvidenceLevel::Matched {
                return Err(AppError::PolicyDenied {
                    reason: PolicyDenialReason::UnknownProtocol,
                    detail: "Active protocol query blocked on unmatched/unknown device".to_string(),
                });
            }
            return Ok(());
        }
        if ambiguous_physical_target {
            return Err(AppError::PolicyDenied {
                reason: PolicyDenialReason::AmbiguousPhysicalTarget,
                detail: "Physical target is ambiguous; writes remain locked".to_string(),
            });
        }
        if evidence_level != ProtocolEvidenceLevel::Verified {
            return Err(AppError::PolicyDenied {
                reason: PolicyDenialReason::UnverifiedOperation,
                detail: "Hardware writes require verified operation evidence".to_string(),
            });
        }
        if self.read_only_mode {
            return Err(AppError::PolicyDenied {
                reason: PolicyDenialReason::ReadOnlyLocked,
                detail: "Session is in read-only mode; unlock control session first".to_string(),
            });
        }
        if op_class == OperationClass::PersistentWrite {
            if current_revision != expected_revision {
                return Err(AppError::PolicyDenied {
                    reason: PolicyDenialReason::StaleRevision,
                    detail: format!(
                        "State revision changed ({expected_revision} != {current_revision}); re-plan before writing"
                    ),
                });
            }
            let supplied = provided_token.ok_or_else(|| AppError::PolicyDenied {
                reason: PolicyDenialReason::WriteApprovalMissing,
                detail: "Persistent write requires an explicit confirmation token".to_string(),
            })?;
            if self.consumed_plan_hashes.contains(&supplied.plan_hash) {
                return Err(AppError::PolicyDenied {
                    reason: PolicyDenialReason::WriteApprovalReused,
                    detail: "Write approval token was already used".to_string(),
                });
            }
            let staged =
                self.pending_write_approval
                    .take()
                    .ok_or_else(|| AppError::PolicyDenied {
                        reason: PolicyDenialReason::WriteApprovalMissing,
                        detail: "No pending staged approval token".to_string(),
                    })?;
            if staged.expires_at_unix_ms > 0 && current_unix_ms() > staged.expires_at_unix_ms {
                return Err(AppError::PolicyDenied {
                    reason: PolicyDenialReason::WriteApprovalExpired,
                    detail: "Write approval token has expired".to_string(),
                });
            }
            if staged != *supplied
                || staged.target_id != target_id
                || staged.endpoint_id.as_deref() != endpoint_id
                || staged.transport != transport
                || staged.provider_id != provider_id
                || staged.generation != self.generation
                || staged.expected_revision != expected_revision
                || staged.plan_hash != plan_hash
            {
                return Err(AppError::PolicyDenied {
                    reason: PolicyDenialReason::WriteApprovalMismatch,
                    detail: "Write approval token does not match canonical execution plan"
                        .to_string(),
                });
            }
            self.record_consumed_plan(staged.plan_hash);
        }
        Ok(())
    }

    fn record_consumed_plan(&mut self, plan_hash: String) {
        if self.consumed_plan_hashes.len() >= MAX_CONSUMED_PLAN_HASHES {
            self.consumed_plan_hashes.remove(0);
        }
        self.consumed_plan_hashes.push(plan_hash);
    }
}
