use crate::error::{AppError, AppResult};
use crate::policy::CommandPolicyGate;
use std::sync::Arc;
use system_core::{OperationClass, PhysicalTransport, ProtocolEvidenceLevel, SessionGeneration};
use system_device_aula::{
    AccessMode, AulaCommand, AulaProfile, AulaService, AulaStateSnapshot, CommandOutcome,
    CommandRequest, HardwareIdentityStatus, WiredTargetScope,
};

/// Narrowly scoped compatibility bridge wrapping `AulaService`.
///
/// Ensures `AulaService`:
/// - Never runs automatic `0x82` HID queries during passive global discovery (`auto_verify = false` until selected)
/// - Is activated ONLY when the user explicitly selects a matched wired AULA target (`258A:010C`, `PhysicalTransport::Usb`)
/// - Routes every command through `CommandPolicyGate` before delegating to `AulaService`
pub struct AulaBridge {
    service: Arc<AulaService>,
    active_for_target: Option<String>,
}

impl AulaBridge {
    pub fn new(service: Arc<AulaService>) -> Self {
        // Keep passive global discovery strictly zero-transfer until a wired AULA target is selected.
        service.set_auto_verify_enabled(false);
        Self {
            service,
            active_for_target: None,
        }
    }

    pub fn service(&self) -> &Arc<AulaService> {
        &self.service
    }

    pub fn deactivate(&mut self) {
        self.active_for_target = None;
        self.service.set_target_scope(None);
        self.service.set_auto_verify_enabled(false);
        let _ = self.service.cancel_active();
        let _ = self.service.set_read_only_mode(true);
    }

    /// Activates the wired AULA bridge for an explicitly selected, matched wired target,
    /// scoping `AulaService` to the exact physical `container_id` / `device_paths` so
    /// coexisting Bluetooth or 2.4 GHz entries never cause `AmbiguousDevice`.
    pub fn activate_for_wired_target(
        &mut self,
        runtime_id: &str,
        transport: PhysicalTransport,
        vid: Option<u16>,
        pid: Option<u16>,
        container_id: Option<String>,
        device_paths: Vec<String>,
    ) -> AppResult<Option<AulaStateSnapshot>> {
        if transport != PhysicalTransport::Usb || vid != Some(0x258A) || pid != Some(0x010C) {
            self.deactivate();
            return Ok(None);
        }
        self.active_for_target = Some(runtime_id.to_string());
        self.service.set_target_scope(Some(WiredTargetScope {
            container_id,
            device_paths,
        }));
        self.service.set_auto_verify_enabled(true);
        let _ = self.service.set_read_only_mode(true);
        let snap = self.service.refresh()?;
        Ok(Some(snap))
    }

    pub fn current_snapshot(&self, runtime_id: &str) -> Option<AulaStateSnapshot> {
        if self.active_for_target.as_deref() != Some(runtime_id) {
            return None;
        }
        self.service.snapshot().ok()
    }

    pub fn evidence_level(&self, runtime_id: &str) -> ProtocolEvidenceLevel {
        if let Some(snap) = self.current_snapshot(runtime_id)
            && matches!(
                snap.overview.identity_status,
                HardwareIdentityStatus::Verified { .. }
            )
        {
            return ProtocolEvidenceLevel::Verified;
        }
        ProtocolEvidenceLevel::Matched
    }

    pub fn set_read_only(&self, read_only: bool) -> AppResult<AulaStateSnapshot> {
        Ok(self.service.set_read_only_mode(read_only)?)
    }

    pub fn execute_gated(
        &self,
        policy: &mut CommandPolicyGate,
        runtime_id: &str,
        transport: PhysicalTransport,
        generation: SessionGeneration,
        ambiguous: bool,
        request: CommandRequest,
    ) -> AppResult<(CommandOutcome, AulaStateSnapshot)> {
        if self.active_for_target.as_deref() != Some(runtime_id) {
            return Err(AppError::DeviceNotFound(
                "AULA bridge is not active for the selected device".to_string(),
            ));
        }

        let op_class = match request.command.access_mode() {
            AccessMode::ReadOnly => match &request.command {
                AulaCommand::RefreshDevice => OperationClass::StandardReadOnly,
                _ => OperationClass::VerifiedActiveQuery,
            },
            AccessMode::VolatileWrite => OperationClass::TemporaryWrite,
            AccessMode::PersistentWrite => OperationClass::PersistentWrite,
        };

        let evidence = self.evidence_level(runtime_id);
        if op_class == OperationClass::PersistentWrite && request.confirm_persistent_write {
            // Stage a single-use token bound to this exact command & generation when the user
            // has explicitly confirmed the persistent write in the AULA confirmation dialog.
            let _ = policy.stage_write_approval_bound(
                Some("aula_col06".to_string()),
                "aula.wired_520",
                0,
                &format!("{}|{}|{}", runtime_id, generation.0, request.command.name()),
            );
        }

        policy.authorize_operation(
            runtime_id,
            transport,
            generation,
            evidence,
            ambiguous,
            op_class,
            request.dry_run,
            request.confirm_persistent_write,
        )?;

        let outcome = self.service.execute(request)?;
        let snap = self.service.snapshot()?;
        Ok((outcome, snap))
    }

    pub fn set_active_profile(&self, profile: AulaProfile) -> AppResult<AulaStateSnapshot> {
        Ok(self.service.set_active_profile(profile)?)
    }
}
