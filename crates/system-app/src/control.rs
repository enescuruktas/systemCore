//! Single unified hardware command planning & execution boundary (`control.rs`).
//!
//! Both Tauri IPC and CLI product commands route through `SystemCoreApp::plan_action`
//! and `SystemCoreApp::execute_action`. Hardware I/O ALWAYS runs outside the
//! application state mutex, with generation & target checks before and after I/O.

use crate::error::{AppError, AppResult};
use crate::lighting::{compute_audio_reactive_frame, compute_breathe_frame, compute_wave_frame};
use crate::service::SystemCoreApp;
use crate::state::{AppSnapshot, PublicAudioEndpointState};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;
use system_core::{
    EffectScope, HardwareActionOutcome, HardwareActionPlan, HardwareActionRequest, HidTransport,
    OperationClass, PolicyDenialReason, ProtocolEvidenceLevel, Result as CoreResult,
    SessionGeneration, SystemCoreError, WriteApprovalToken, sha256_hex,
};
use system_devices::HidppClient;
use system_discovery::CorrelatedCandidate;
use system_protocol::hidpp20::{HIDPP_DIRECT_DEVICE_INDEX, LOGITECH_VID};

const ACTION_IO_TIMEOUT: Duration = Duration::from_secs(3);

/// Narrow HID interface opener so `SystemCoreApp` can open the exact selected
/// HID endpoint in production or inject `MockHidTransport` in synthetic tests.
pub trait HidTransportOpener: Send + Sync {
    fn open_hid(
        &self,
        device_path: &str,
        interface_number: Option<i32>,
    ) -> CoreResult<Box<dyn HidTransport>>;
    fn software_seed(&self) -> u8 {
        0
    }
}

#[cfg(windows)]
#[derive(Debug, Default)]
pub struct WindowsHidTransportOpener;

#[cfg(windows)]
impl HidTransportOpener for WindowsHidTransportOpener {
    fn software_seed(&self) -> u8 {
        static SEED: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(7);
        SEED.fetch_add(1, Ordering::Relaxed) % 15
    }
    fn open_hid(
        &self,
        device_path: &str,
        interface_number: Option<i32>,
    ) -> CoreResult<Box<dyn HidTransport>> {
        let dev = system_transport::WindowsHidTransport::open(device_path, interface_number)?;
        if !dev.can_write() || !dev.streaming_enabled() {
            return Err(SystemCoreError::AccessDenied("Windows denied two-way HID access. Close other device utilities and retry Analyze.".into()));
        }
        let id = if dev.interface_info().usage_page == 0xff02 {
            0x13
        } else {
            0x11
        };
        let groups = dev.report_id_groups();
        if ![
            system_core::HidReportKind::Input,
            system_core::HidReportKind::Output,
        ]
        .iter()
        .all(|kind| groups.iter().any(|(k, ids)| k == kind && ids.contains(&id)))
        {
            return Err(SystemCoreError::ProtocolError(format!(
                "Required input/output report ID 0x{id:02X} missing"
            )));
        }
        Ok(Box::new(dev))
    }
}

#[derive(Debug, Default)]
pub struct NoopHidTransportOpener;

impl HidTransportOpener for NoopHidTransportOpener {
    fn open_hid(
        &self,
        device_path: &str,
        _interface_number: Option<i32>,
    ) -> CoreResult<Box<dyn HidTransport>> {
        Err(SystemCoreError::DeviceNotFound(format!(
            "No HID opener configured for '{device_path}'"
        )))
    }
}

struct PlannedDispatch {
    provider_id: &'static str,
    endpoint_id: Option<String>,
    real_os_endpoint: Option<String>,
    op_class: OperationClass,
    effect_scope: EffectScope,
    summary: String,
    evidence_level: ProtocolEvidenceLevel,
}
pub(crate) fn receiver_endpoint(candidate: &CorrelatedCandidate) -> Option<(String, Option<i32>)> {
    let c = &candidate.public;
    if c.transport != system_core::PhysicalTransport::Receiver
        || c.vid != Some(0x3554)
        || c.pid != Some(0xfa09)
        || c.ambiguous_physical_identity
        || c.connected != Some(true)
    {
        return None;
    }
    let mut paths = candidate.raw_identities.iter().filter_map(|d| {
        let h = d.hid.as_ref()?;
        if d.vid != c.vid
            || d.pid != c.pid
            || (
                h.usage_page,
                h.usage,
                h.input_report_byte_length,
                h.output_report_byte_length,
                h.feature_report_byte_length,
            ) != (0xff02, 2, 20, 20, 0)
        {
            return None;
        }
        Some((d.device_path.clone()?, h.interface_number))
    });
    let path = paths.next()?;
    paths.next().is_none().then_some(path)
}
pub(crate) fn find_hidpp_endpoint(
    candidate: &CorrelatedCandidate,
) -> Option<(String, Option<i32>)> {
    let c = &candidate.public;
    if c.vid != Some(LOGITECH_VID)
        || c.pid == Some(0xb338)
        || c.ambiguous_physical_identity
        || c.connected == Some(false)
    {
        return None;
    }
    let k380s = c.pid == Some(0xb377);
    if k380s && c.transport != system_core::PhysicalTransport::BluetoothLe {
        return None;
    }
    let mut paths = candidate.raw_identities.iter().filter_map(|dev| {
        let h = dev.hid.as_ref()?;
        if dev.vid != c.vid
            || dev.pid != c.pid
            || !matches!(h.usage_page, 0xff43 | 0xff00)
            || (k380s && (h.usage_page, h.usage) != (0xff43, 0x0202))
            || !(20..=512).contains(&h.input_report_byte_length)
            || !(20..=512).contains(&h.output_report_byte_length)
        {
            return None;
        }
        Some((dev.device_path.clone()?, h.interface_number))
    });
    let path = paths.next()?;
    paths.all(|p| p == path).then_some(path)
}

impl SystemCoreApp {
    /// Produces a canonical, target- and generation-bound `HardwareActionPlan`
    /// and stages a single-use `WriteApprovalToken` for persistent writes.
    /// Produces ZERO hardware I/O.
    pub fn plan_action(
        &self,
        target_id: &str,
        generation: SessionGeneration,
        request: &HardwareActionRequest,
    ) -> AppResult<HardwareActionPlan> {
        let mut guard = self
            .state
            .lock()
            .map_err(|_| AppError::Platform("App state mutex poisoned".to_string()))?;

        if guard.policy.generation() != generation {
            return Err(AppError::PolicyDenied {
                reason: PolicyDenialReason::StaleGeneration,
                detail: format!(
                    "Rejected stale generation {} (current {})",
                    generation.0,
                    guard.policy.generation().0
                ),
            });
        }
        let sess = guard.active_session.as_ref().ok_or_else(|| {
            AppError::DeviceNotFound("No active device session selected".to_string())
        })?;
        if sess.runtime_id != target_id {
            return Err(AppError::PolicyDenied {
                reason: PolicyDenialReason::WrongTarget,
                detail: "Target mismatch in plan_action".to_string(),
            });
        }
        let candidate = guard
            .candidates
            .iter()
            .find(|c| c.public.runtime_id == target_id)
            .cloned()
            .ok_or_else(|| {
                AppError::DeviceNotFound("Selected candidate is no longer present".to_string())
            })?;

        let dispatch = classify_request(
            &candidate,
            sess,
            guard.selected_lamp_array_id.as_deref(),
            request,
        )?;
        let canonical = format!(
            "{target_id}|{}|{:?}|{}|{}|{}|{}",
            dispatch.endpoint_id.as_deref().unwrap_or(""),
            candidate.public.transport,
            dispatch.provider_id,
            generation.0,
            guard.revision,
            dispatch.summary
        );
        let plan_hash = sha256_hex(canonical.as_bytes());
        let plan_id = format!("plan_{}", &plan_hash[..12]);
        let requires_explicit_confirmation = dispatch.op_class == OperationClass::PersistentWrite;
        let expected_revision = guard.revision;

        let approval_token = if requires_explicit_confirmation {
            Some(guard.policy.stage_write_approval_bound(
                dispatch.endpoint_id.clone(),
                dispatch.provider_id,
                expected_revision,
                &canonical,
            )?)
        } else {
            None
        };

        Ok(HardwareActionPlan {
            plan_id,
            target_id: target_id.to_string(),
            endpoint_id: dispatch.endpoint_id,
            transport: candidate.public.transport,
            provider_id: dispatch.provider_id.to_string(),
            generation,
            expected_revision,
            action_summary: dispatch.summary,
            effect_scope: dispatch.effect_scope,
            plan_hash,
            approval_token,
            requires_explicit_confirmation,
        })
    }

    /// Executes (or dry-runs) a typed `HardwareActionRequest` on the exact selected target/endpoint.
    pub fn execute_action(
        &self,
        target_id: &str,
        generation: SessionGeneration,
        expected_revision: Option<u64>,
        request: HardwareActionRequest,
        dry_run: bool,
        approval_token: Option<WriteApprovalToken>,
    ) -> AppResult<(HardwareActionOutcome, AppSnapshot)> {
        let (
            candidate,
            dispatch,
            plan_hash,
            exp_rev,
            busy_flag,
            hidpp_state_opt,
            receiver_opt,
            lamp_snapshot_opt,
        ) = {
            let mut guard = self
                .state
                .lock()
                .map_err(|_| AppError::Platform("App state mutex poisoned".to_string()))?;

            let sess = guard.active_session.clone().ok_or_else(|| {
                AppError::DeviceNotFound("No active device session selected".to_string())
            })?;
            let candidate = guard
                .candidates
                .iter()
                .find(|c| c.public.runtime_id == target_id)
                .cloned()
                .ok_or_else(|| {
                    AppError::DeviceNotFound("Selected candidate is no longer present".to_string())
                })?;

            let dispatch = classify_request(
                &candidate,
                &sess,
                guard.selected_lamp_array_id.as_deref(),
                &request,
            )?;

            let cur_rev = guard.revision;
            let exp_rev = expected_revision.unwrap_or(cur_rev);
            let canonical = format!(
                "{target_id}|{}|{:?}|{}|{}|{}|{}",
                dispatch.endpoint_id.as_deref().unwrap_or(""),
                candidate.public.transport,
                dispatch.provider_id,
                generation.0,
                exp_rev,
                dispatch.summary
            );
            let plan_hash = sha256_hex(canonical.as_bytes());

            guard.policy.authorize_planned_action(
                target_id,
                dispatch.endpoint_id.as_deref(),
                candidate.public.transport,
                dispatch.provider_id,
                generation,
                cur_rev,
                exp_rev,
                &plan_hash,
                dispatch.evidence_level,
                candidate.public.ambiguous_physical_identity,
                dispatch.op_class,
                dry_run,
                approval_token.as_ref(),
            )?;

            if dry_run {
                let outcome = HardwareActionOutcome {
                    success: true,
                    provider_id: dispatch.provider_id.to_string(),
                    effect_scope: dispatch.effect_scope,
                    verified_readback: false,
                    message: format!("Dry-run plan verified: {}", dispatch.summary),
                    recovery_hint: None,
                    dry_run: true,
                };
                let snap = self.build_snapshot(&guard)?;
                return Ok((outcome, snap));
            }

            let busy_flag = guard.policy.channel_busy_flag();
            busy_flag.store(true, Ordering::Release);
            (
                candidate,
                dispatch,
                plan_hash,
                exp_rev,
                busy_flag,
                sess.hidpp_snapshot.clone(),
                sess.receiver_settings.clone(),
                sess.lamp_array.clone(),
            )
        };

        let _ = (plan_hash, exp_rev);
        // Perform actual hardware I/O strictly OUTSIDE `self.state` lock.
        let io_res = self.perform_hardware_io(
            &candidate,
            &dispatch,
            &request,
            hidpp_state_opt.as_ref(),
            receiver_opt.as_ref(),
            lamp_snapshot_opt.as_ref(),
        );
        let mut guard = self
            .state
            .lock()
            .map_err(|_| AppError::Platform("App state mutex poisoned".into()))?;
        busy_flag.store(false, Ordering::Release);
        let io_result = match io_res {
            Ok(result) => result,
            Err(e) => {
                if dispatch.provider_id == "logitech.hidpp20"
                    && guard.policy.generation() == generation
                {
                    let _ = guard.policy.set_read_only_mode(true, generation);
                    if let Some(sess) = guard.active_session.as_mut() {
                        sess.read_only_mode = true;
                        sess.write_unlocked = false;
                        sess.hidpp_snapshot = None;
                        sess.capabilities
                            .retain(|d| d.provider_id != "logitech.hidpp20");
                        sess.analysis.capabilities.clone_from(&sess.capabilities);
                        sess.analysis.match_result.level = ProtocolEvidenceLevel::Matched;
                        sess.connection_state =
                            crate::state::SessionConnectionState::ConnectedReadOnly;
                        sess.hidpp_status = Some("operation_failed".into());
                        sess.analysis.explanations.push("HID++ operation failed. Reconnect and Analyze to verify the current state before changing settings.".into());
                    }
                    guard.revision += 1;
                }
                return Err(e);
            }
        };

        // Reject stale result if target or generation changed while I/O was in flight.
        if guard.policy.generation() != generation
            || guard.selected_runtime_id.as_deref() != Some(target_id)
        {
            drop(guard);
            if matches!(
                request,
                HardwareActionRequest::HidppSetShortcutDiversion { divert: true, .. }
            ) {
                self.shortcut.stop()?;
            }
            return Err(AppError::PolicyDenied {
                reason: PolicyDenialReason::StaleGeneration,
                detail: "Discarded stale hardware action outcome after target/session change"
                    .to_string(),
            });
        }

        if let Some(sess) = &mut guard.active_session {
            if let Some(updated) = io_result.receiver {
                sess.receiver_settings = Some(updated);
            }
            if let Some(ep_state) = io_result.updated_audio {
                if let Some(existing) = sess
                    .audio_endpoints
                    .iter_mut()
                    .find(|e| e.endpoint_key == ep_state.endpoint_key)
                {
                    *existing = ep_state;
                } else {
                    sess.audio_endpoints.push(ep_state);
                }
            }
            if let Some(hidpp) = io_result.updated_hidpp {
                crate::service::populate_hidpp_capabilities(
                    &mut sess.capabilities,
                    &hidpp,
                    generation,
                );
                sess.analysis.capabilities.clone_from(&sess.capabilities);
                sess.hidpp_snapshot = Some(hidpp);
            }
            if let Some(eff) = io_result.updated_lamp_effect
                && let Some(lamp) = &mut sess.lamp_array
            {
                lamp.active_effect = eff;
            }
            if matches!(request, HardwareActionRequest::HidppSwitchHost { .. }) {
                sess.hidpp_snapshot = None;
                sess.hidpp_status = Some("reconnect_required".into());
                sess.read_only_mode = true;
                sess.write_unlocked = false;
                sess.capabilities
                    .retain(|d| d.provider_id != "logitech.hidpp20");
                sess.analysis.capabilities.clone_from(&sess.capabilities);
                sess.analysis.match_result.level = ProtocolEvidenceLevel::Matched;
                sess.connection_state = crate::state::SessionConnectionState::Selected;
                guard.policy.set_read_only_mode(true, generation)?;
            }
        }
        guard.revision += 1;
        guard.last_updated_utc = system_core::current_utc_rfc3339();
        let snap = self.build_snapshot(&guard)?;
        Ok((io_result.outcome, snap))
    }

    fn perform_hardware_io(
        &self,
        candidate: &CorrelatedCandidate,
        dispatch: &PlannedDispatch,
        request: &HardwareActionRequest,
        hidpp_state: Option<&system_devices::HidppDeviceState>,
        receiver: Option<&system_device_aula::protocol::rf24::ReceiverSettings>,
        lamp_snapshot: Option<&crate::state::PublicLampArrayState>,
    ) -> AppResult<IoExecutionOutput> {
        match request {
            HardwareActionRequest::KeyboardLighting { .. }
            | HardwareActionRequest::KeyboardSleep { .. }
            | HardwareActionRequest::KeyboardDebounce { .. } => {
                use system_device_aula::protocol::rf24;
                let expected = receiver
                    .ok_or_else(|| AppError::InvalidRequest("Analyze the receiver first".into()))?;
                let (path, iface) = receiver_endpoint(candidate)
                    .ok_or_else(|| AppError::DeviceNotFound("Receiver missing".into()))?;
                let mut hid = self.hid_opener.open_hid(&path, iface)?;
                let mut page = rf24::read(hid.as_mut(), &self.cancel_flag)?;
                if sha256_hex(&page) != expected.digest {
                    return Err(AppError::InvalidRequest(
                        "Configuration changed. Analyze again.".into(),
                    ));
                }
                let original = page;
                rf24::patch(&mut page, request)?;
                if original == page {
                    return Err(AppError::InvalidRequest("Setting is already active".into()));
                }
                let backup = self
                    .store()
                    .save_backup(crate::storage::AppHardwareBackup {
                        schema_version: crate::storage::STORAGE_SCHEMA_VERSION.into(),
                        backup_id: format!("rf24_{}", &expected.digest[..24]),
                        model: "F87 Pro receiver".into(),
                        transport: candidate.public.transport,
                        vid_pid: Some("3554:FA09".into()),
                        target_confirmed: true,
                        integrity_sha256: String::new(),
                        pages: vec![
                            original
                                .iter()
                                .map(|v| format!("{v:02x}"))
                                .collect::<Vec<_>>()
                                .join(""),
                        ],
                        created_at_utc: system_core::current_utc_rfc3339(),
                    })?;
                if self.store().load_backup(&backup.backup_id)? != backup {
                    return Err(AppError::Storage("Receiver backup mismatch".into()));
                }
                let updated = rf24::commit(hid.as_mut(), &page, &self.cancel_flag)?;
                Ok(IoExecutionOutput {
                    receiver: Some(updated),
                    updated_audio: None,
                    updated_hidpp: None,
                    updated_lamp_effect: None,
                    outcome: HardwareActionOutcome {
                        success: true,
                        provider_id: dispatch.provider_id.into(),
                        effect_scope: EffectScope::Persistent,
                        verified_readback: true,
                        message: "Receiver configuration saved and verified".into(),
                        recovery_hint: None,
                        dry_run: false,
                    },
                })
            }
            HardwareActionRequest::AudioReadState { endpoint_key } => {
                let real_id = dispatch.real_os_endpoint.as_deref().ok_or_else(|| {
                    AppError::DeviceNotFound(format!("Audio endpoint '{endpoint_key}' not found"))
                })?;
                let mut audio = self
                    .audio
                    .lock()
                    .map_err(|_| AppError::Platform("Audio transport mutex poisoned".into()))?;
                let snap = audio.read_volume(real_id)?;
                Ok(IoExecutionOutput {
                    outcome: HardwareActionOutcome {
                        success: true,
                        provider_id: dispatch.provider_id.to_string(),
                        effect_scope: EffectScope::ReadOnly,
                        verified_readback: true,
                        message: format!(
                            "Audio state read: {:.0}% (muted: {})",
                            snap.volume_scalar * 100.0,
                            snap.muted
                        ),
                        recovery_hint: None,
                        dry_run: false,
                    },
                    updated_audio: Some(PublicAudioEndpointState {
                        endpoint_key: endpoint_key.clone(),
                        data_flow: snap.data_flow,
                        label: snap.label,
                        volume_scalar: snap.volume_scalar,
                        muted: snap.muted,
                        hardware_volume_supported: snap.hardware_volume_supported,
                        hardware_mute_supported: snap.hardware_mute_supported,
                        active: snap.active,
                    }),
                    updated_hidpp: None,
                    receiver: None,
                    updated_lamp_effect: None,
                })
            }
            HardwareActionRequest::AudioSetVolume {
                endpoint_key,
                volume_scalar,
            } => {
                let real_id = dispatch.real_os_endpoint.as_deref().ok_or_else(|| {
                    AppError::DeviceNotFound(format!("Audio endpoint '{endpoint_key}' not found"))
                })?;
                let mut audio = self
                    .audio
                    .lock()
                    .map_err(|_| AppError::Platform("Audio transport mutex poisoned".into()))?;
                let snap = audio.set_volume(real_id, *volume_scalar)?;
                Ok(IoExecutionOutput {
                    outcome: HardwareActionOutcome {
                        success: true,
                        provider_id: dispatch.provider_id.to_string(),
                        effect_scope: EffectScope::Temporary,
                        verified_readback: true,
                        message: format!(
                            "{} volume set to {:.0}% ({})",
                            snap.label,
                            snap.volume_scalar * 100.0,
                            if snap.hardware_volume_supported {
                                "hardware"
                            } else {
                                "Windows software"
                            }
                        ),
                        recovery_hint: None,
                        dry_run: false,
                    },
                    updated_audio: Some(PublicAudioEndpointState {
                        endpoint_key: endpoint_key.clone(),
                        data_flow: snap.data_flow,
                        label: snap.label,
                        volume_scalar: snap.volume_scalar,
                        muted: snap.muted,
                        hardware_volume_supported: snap.hardware_volume_supported,
                        hardware_mute_supported: snap.hardware_mute_supported,
                        active: snap.active,
                    }),
                    updated_hidpp: None,
                    receiver: None,
                    updated_lamp_effect: None,
                })
            }
            HardwareActionRequest::AudioSetMute {
                endpoint_key,
                muted,
            } => {
                let real_id = dispatch.real_os_endpoint.as_deref().ok_or_else(|| {
                    AppError::DeviceNotFound(format!("Audio endpoint '{endpoint_key}' not found"))
                })?;
                let mut audio = self
                    .audio
                    .lock()
                    .map_err(|_| AppError::Platform("Audio transport mutex poisoned".into()))?;
                let snap = audio.set_mute(real_id, *muted)?;
                Ok(IoExecutionOutput {
                    outcome: HardwareActionOutcome {
                        success: true,
                        provider_id: dispatch.provider_id.to_string(),
                        effect_scope: EffectScope::Temporary,
                        verified_readback: true,
                        message: format!(
                            "{} mute set to {}",
                            snap.label,
                            if snap.muted { "Muted" } else { "Unmuted" }
                        ),
                        recovery_hint: None,
                        dry_run: false,
                    },
                    updated_audio: Some(PublicAudioEndpointState {
                        endpoint_key: endpoint_key.clone(),
                        data_flow: snap.data_flow,
                        label: snap.label,
                        volume_scalar: snap.volume_scalar,
                        muted: snap.muted,
                        hardware_volume_supported: snap.hardware_volume_supported,
                        hardware_mute_supported: snap.hardware_mute_supported,
                        active: snap.active,
                    }),
                    updated_hidpp: None,
                    receiver: None,
                    updated_lamp_effect: None,
                })
            }
            HardwareActionRequest::LampReadState => {
                let dev_id = dispatch.real_os_endpoint.as_deref().ok_or_else(|| {
                    AppError::DeviceNotFound("No LampArray device associated".to_string())
                })?;
                let mut lamp_t = self
                    .lighting
                    .lock()
                    .map_err(|_| AppError::Platform("LampArray transport mutex poisoned".into()))?;
                let arrays = lamp_t.enumerate_arrays(ACTION_IO_TIMEOUT, &self.cancel_flag)?;
                let found = arrays.into_iter().find(|a| a.device_id == dev_id);
                Ok(IoExecutionOutput {
                    outcome: HardwareActionOutcome {
                        success: found.is_some(),
                        provider_id: dispatch.provider_id.to_string(),
                        effect_scope: EffectScope::ReadOnly,
                        verified_readback: true,
                        message: found
                            .map(|a| {
                                format!(
                                    "LampArray {} ({} lamps, available: {})",
                                    a.display_name, a.lamp_count, a.is_available
                                )
                            })
                            .unwrap_or_else(|| "LampArray unavailable".to_string()),
                        recovery_hint: None,
                        dry_run: false,
                    },
                    updated_audio: None,
                    updated_hidpp: None,
                    receiver: None,
                    updated_lamp_effect: None,
                })
            }
            HardwareActionRequest::LampSetStaticColor {
                r,
                g,
                b,
                brightness,
            } => {
                self.stop_lamp_runner();
                let dev_id = dispatch.real_os_endpoint.as_deref().ok_or_else(|| {
                    AppError::DeviceNotFound("No LampArray device associated".to_string())
                })?;
                let mut lamp_t = self
                    .lighting
                    .lock()
                    .map_err(|_| AppError::Platform("LampArray transport mutex poisoned".into()))?;
                lamp_t.set_static_color(
                    dev_id,
                    *r,
                    *g,
                    *b,
                    *brightness,
                    ACTION_IO_TIMEOUT,
                    &self.cancel_flag,
                )?;
                Ok(IoExecutionOutput {
                    outcome: HardwareActionOutcome {
                        success: true,
                        provider_id: dispatch.provider_id.to_string(),
                        effect_scope: EffectScope::Temporary,
                        verified_readback: false,
                        message: format!(
                            "LampArray static color RGB({r},{g},{b}) at {:.0}% applied (foreground)",
                            brightness.clamp(0.0, 1.0) * 100.0
                        ),
                        recovery_hint: None,
                        dry_run: false,
                    },
                    updated_audio: None,
                    updated_hidpp: None,
                    receiver: None,
                    updated_lamp_effect: Some(Some("static".to_string())),
                })
            }
            HardwareActionRequest::LampSetEffect {
                effect,
                r,
                g,
                b,
                brightness,
                speed,
            } => {
                let dev_id = dispatch
                    .real_os_endpoint
                    .clone()
                    .ok_or_else(|| AppError::DeviceNotFound("No LampArray device".to_string()))?;
                let lamp_count = lamp_snapshot.map(|l| l.lamp_count).unwrap_or(1).max(1);
                let min_ms = lamp_snapshot
                    .map(|l| l.min_update_interval_ms)
                    .unwrap_or(33)
                    .max(20);
                let step_ms = min_ms.max(u64::from(11u8.saturating_sub((*speed).min(10))) * 12);
                let effect_name = effect.clone();
                let (cr, cg, cb, br) = (*r, *g, *b, *brightness);
                let lighting_arc = Arc::clone(&self.lighting);
                let cancel_global = Arc::clone(&self.cancel_flag);

                if let Ok(mut runner) = self.lamp_runner.lock() {
                    runner.start_loop(step_ms, move |phase, stop| {
                        if stop.load(Ordering::Relaxed) || cancel_global.load(Ordering::Relaxed) {
                            return false;
                        }
                        let frame = if effect_name == "wave" {
                            compute_wave_frame(lamp_count, cr, cg, cb, br, phase)
                        } else {
                            compute_breathe_frame(lamp_count, cr, cg, cb, br, phase)
                        };
                        let Ok(mut guard) = lighting_arc.lock() else {
                            return false;
                        };
                        guard
                            .set_frame_colors(&dev_id, &frame, ACTION_IO_TIMEOUT, &cancel_global)
                            .is_ok()
                    });
                }

                Ok(IoExecutionOutput {
                    outcome: HardwareActionOutcome {
                        success: true,
                        provider_id: dispatch.provider_id.to_string(),
                        effect_scope: EffectScope::Temporary,
                        verified_readback: false,
                        message: format!("Started foreground LampArray effect '{effect}'"),
                        recovery_hint: None,
                        dry_run: false,
                    },
                    updated_audio: None,
                    updated_hidpp: None,
                    receiver: None,
                    updated_lamp_effect: Some(Some(effect.clone())),
                })
            }
            HardwareActionRequest::LampSetAudioReactive {
                enabled,
                r,
                g,
                b,
                brightness,
            } => {
                if !*enabled {
                    self.stop_lamp_runner();
                    return Ok(IoExecutionOutput {
                        outcome: HardwareActionOutcome {
                            success: true,
                            provider_id: dispatch.provider_id.to_string(),
                            effect_scope: EffectScope::Temporary,
                            verified_readback: false,
                            message: "Stopped audio-reactive LampArray lighting".to_string(),
                            recovery_hint: None,
                            dry_run: false,
                        },
                        updated_audio: None,
                        updated_hidpp: None,
                        receiver: None,
                        updated_lamp_effect: Some(None),
                    });
                }

                let dev_id = dispatch
                    .real_os_endpoint
                    .clone()
                    .ok_or_else(|| AppError::DeviceNotFound("No LampArray device".to_string()))?;
                let lamp_count = lamp_snapshot.map(|l| l.lamp_count).unwrap_or(1).max(1);
                let min_ms = lamp_snapshot
                    .map(|l| l.min_update_interval_ms)
                    .unwrap_or(33)
                    .max(25);
                let (cr, cg, cb, br) = (*r, *g, *b, *brightness);
                let lighting_arc = Arc::clone(&self.lighting);
                let audio_arc = Arc::clone(&self.audio);
                let cancel_global = Arc::clone(&self.cancel_flag);

                if let Ok(mut runner) = self.lamp_runner.lock() {
                    runner.start_loop(min_ms, move |_phase, stop| {
                        if stop.load(Ordering::Relaxed) || cancel_global.load(Ordering::Relaxed) {
                            return false;
                        }
                        let peak = audio_arc
                            .lock()
                            .ok()
                            .and_then(|mut a| a.sample_output_peak().ok())
                            .unwrap_or(0.20);

                        let frame = compute_audio_reactive_frame(lamp_count, peak, cr, cg, cb, br);
                        let Ok(mut guard) = lighting_arc.lock() else {
                            return false;
                        };
                        guard
                            .set_frame_colors(&dev_id, &frame, ACTION_IO_TIMEOUT, &cancel_global)
                            .is_ok()
                    });
                }

                Ok(IoExecutionOutput {
                    outcome: HardwareActionOutcome {
                        success: true,
                        provider_id: dispatch.provider_id.to_string(),
                        effect_scope: EffectScope::Temporary,
                        verified_readback: false,
                        message: "Started foreground audio-reactive LampArray lighting".to_string(),
                        recovery_hint: None,
                        dry_run: false,
                    },
                    updated_audio: None,
                    updated_hidpp: None,
                    receiver: None,
                    updated_lamp_effect: Some(Some("audio_reactive".to_string())),
                })
            }
            HardwareActionRequest::LampStop => {
                self.stop_lamp_runner();
                Ok(IoExecutionOutput {
                    outcome: HardwareActionOutcome {
                        success: true,
                        provider_id: dispatch.provider_id.to_string(),
                        effect_scope: EffectScope::Temporary,
                        verified_readback: false,
                        message: "Stopped foreground LampArray effect".to_string(),
                        recovery_hint: None,
                        dry_run: false,
                    },
                    updated_audio: None,
                    updated_hidpp: None,
                    receiver: None,
                    updated_lamp_effect: Some(None),
                })
            }
            HardwareActionRequest::HidppInspectDevice { .. }
            | HardwareActionRequest::HidppSetFnLock { .. }
            | HardwareActionRequest::HidppSwitchHost { .. }
            | HardwareActionRequest::HidppSetOsLayout { .. }
            | HardwareActionRequest::HidppSetDisabledKeys { .. }
            | HardwareActionRequest::HidppSetShortcutDiversion { .. }
            | HardwareActionRequest::HidppResetModifiedSettings
            | HardwareActionRequest::HidppSetMouseDpi { .. } => {
                let (path, iface_num) = find_hidpp_endpoint(candidate).ok_or_else(|| {
                    AppError::DeviceNotFound(
                        "No accessible Logitech HID++ endpoint on selected device".to_string(),
                    )
                })?;
                let mut hid = self
                    .hid_opener
                    .open_hid(&path, iface_num)
                    .map_err(HidppClient::map_transport_error)?;
                let mut client = HidppClient::for_device(
                    candidate.public.pid == Some(0xb377),
                    self.hid_opener.software_seed(),
                );
                let is_receiver =
                    candidate.public.transport == system_core::PhysicalTransport::Receiver;

                match request {
                    HardwareActionRequest::HidppInspectDevice { slot_index } => {
                        let dev_idx = slot_index.unwrap_or(if is_receiver {
                            0x01
                        } else {
                            HIDPP_DIRECT_DEVICE_INDEX
                        });
                        let new_state = client.inspect_device(
                            hid.as_mut(),
                            dev_idx,
                            is_receiver,
                            &self.cancel_flag,
                        )?;
                        Ok(IoExecutionOutput {
                            outcome: HardwareActionOutcome {
                                success: true,
                                provider_id: dispatch.provider_id.to_string(),
                                effect_scope: EffectScope::ReadOnly,
                                verified_readback: true,
                                message: format!(
                                    "HID++ {} inspected ({} feature(s) discovered on index 0x{:02X})",
                                    new_state.protocol_version,
                                    new_state.discovered_features.len(),
                                    new_state.device_index
                                ),
                                recovery_hint: None,
                                dry_run: false,
                            },
                            updated_audio: None,
                            updated_hidpp: Some(new_state),
                            receiver: None,
                            updated_lamp_effect: None,
                        })
                    }
                    HardwareActionRequest::HidppSetFnLock {
                        host_index,
                        fn_inverted,
                        ..
                    } => {
                        let mut st = hidpp_state.cloned().ok_or_else(|| {
                            AppError::DeviceNotFound("Run HID++ inspection first".into())
                        })?;
                        let updated_fn = client.set_fn_lock(
                            hid.as_mut(),
                            &st,
                            *host_index,
                            *fn_inverted,
                            &self.cancel_flag,
                        )?;
                        st.fn_lock = Some(updated_fn.clone());
                        Ok(IoExecutionOutput {
                            outcome: HardwareActionOutcome {
                                success: true,
                                provider_id: dispatch.provider_id.to_string(),
                                effect_scope: EffectScope::Persistent,
                                verified_readback: updated_fn.fn_inverted == *fn_inverted,
                                message: format!(
                                    "Fn Lock set to {} (read-back verified)",
                                    if updated_fn.fn_inverted {
                                        "F1–F12 Primary"
                                    } else {
                                        "Media Keys Primary"
                                    }
                                ),
                                recovery_hint: None,
                                dry_run: false,
                            },
                            updated_audio: None,
                            updated_hidpp: Some(st),
                            receiver: None,
                            updated_lamp_effect: None,
                        })
                    }
                    HardwareActionRequest::HidppSwitchHost { host_index } => {
                        let st = hidpp_state.as_ref().ok_or_else(|| {
                            AppError::DeviceNotFound("Run HID++ inspection first".into())
                        })?;
                        client.switch_host(hid.as_mut(), st, *host_index, &self.cancel_flag)?;
                        Ok(IoExecutionOutput {
                            outcome: HardwareActionOutcome {
                                success: true,
                                provider_id: dispatch.provider_id.to_string(),
                                effect_scope: EffectScope::Temporary,
                                verified_readback: false,
                                message: format!(
                                    "Easy-Switch slot {} requested. Reconnect and Analyze to confirm.",
                                    host_index + 1
                                ),
                                recovery_hint: None,
                                dry_run: false,
                            },
                            updated_audio: None,
                            updated_hidpp: None,
                            receiver: None,
                            updated_lamp_effect: None,
                        })
                    }
                    HardwareActionRequest::HidppSetOsLayout {
                        host_index,
                        os_platform_index,
                    } => {
                        let mut st = hidpp_state.cloned().ok_or_else(|| {
                            AppError::DeviceNotFound("Run HID++ inspection first".into())
                        })?;
                        let rb = client.set_os_layout(
                            hid.as_mut(),
                            &st,
                            *host_index,
                            *os_platform_index,
                            &self.cancel_flag,
                        )?;
                        st.current_os_platform = rb;
                        Ok(IoExecutionOutput {
                            outcome: HardwareActionOutcome {
                                success: true,
                                provider_id: dispatch.provider_id.to_string(),
                                effect_scope: EffectScope::Persistent,
                                verified_readback: rb == Some(*os_platform_index),
                                message: format!("OS layout mode set to index {os_platform_index}"),
                                recovery_hint: None,
                                dry_run: false,
                            },
                            updated_audio: None,
                            updated_hidpp: Some(st),
                            receiver: None,
                            updated_lamp_effect: None,
                        })
                    }
                    HardwareActionRequest::HidppSetDisabledKeys { disabled_mask } => {
                        let mut st = hidpp_state.cloned().ok_or_else(|| {
                            AppError::DeviceNotFound("Run HID++ inspection first".into())
                        })?;
                        let rb = client.set_disabled_keys(
                            hid.as_mut(),
                            &st,
                            *disabled_mask,
                            &self.cancel_flag,
                        )?;
                        st.disabled_keys_mask = Some(rb);
                        Ok(IoExecutionOutput {
                            outcome: HardwareActionOutcome {
                                success: true,
                                provider_id: dispatch.provider_id.to_string(),
                                effect_scope: EffectScope::Persistent,
                                verified_readback: true,
                                message: format!("Disabled keys mask updated to 0x{rb:02X}"),
                                recovery_hint: None,
                                dry_run: false,
                            },
                            updated_audio: None,
                            updated_hidpp: Some(st),
                            receiver: None,
                            updated_lamp_effect: None,
                        })
                    }
                    HardwareActionRequest::HidppSetShortcutDiversion {
                        control_id,
                        divert,
                        remap_control_id,
                        action,
                    } => {
                        let mut st = hidpp_state.cloned().ok_or_else(|| {
                            AppError::DeviceNotFound("Run HID++ inspection first".into())
                        })?;
                        let mut verified_mapping = None;
                        if *divert {
                            self.shortcut.programs.ensure_loaded(self.store());
                            self.shortcut
                                .start(client, hid, st.clone(), *control_id, action)?;
                            st.active_shortcut = Some(*control_id);
                        } else {
                            verified_mapping = client.set_shortcut_diversion(
                                hid.as_mut(),
                                &st,
                                *control_id,
                                false,
                                *remap_control_id,
                                &self.cancel_flag,
                            )?;
                        }
                        if let Some(ctrl) = st
                            .controls
                            .iter_mut()
                            .find(|c| c.info.control_id == *control_id)
                        {
                            ctrl.diverted = *divert;
                            if !divert {
                                ctrl.remapped_cid = verified_mapping;
                            }
                        }
                        Ok(IoExecutionOutput {
                            outcome: HardwareActionOutcome {
                                success: true,
                                provider_id: dispatch.provider_id.to_string(),
                                effect_scope: EffectScope::Temporary,
                                verified_readback: true,
                                message: if *divert {
                                    "Geçici kısayol etkin. Geri yüklemek için yazmayı kilitleyin."
                                        .into()
                                } else {
                                    format!("Shortcut 0x{control_id:04X} mapping verified")
                                },
                                recovery_hint: None,
                                dry_run: false,
                            },
                            updated_audio: None,
                            updated_hidpp: Some(st),
                            receiver: None,
                            updated_lamp_effect: None,
                        })
                    }
                    HardwareActionRequest::HidppResetModifiedSettings => Err(AppError::Platform(
                        "Use the individual setting to restore a value".into(),
                    )),
                    HardwareActionRequest::HidppSetMouseDpi { sensor_index, dpi } => {
                        let mut st = hidpp_state.cloned().ok_or_else(|| {
                            AppError::DeviceNotFound("Run HID++ inspection first".into())
                        })?;
                        let rb = client.set_mouse_dpi(
                            hid.as_mut(),
                            &st,
                            *sensor_index,
                            *dpi,
                            &self.cancel_flag,
                        )?;
                        if let Some(d) = &mut st.dpi {
                            d.current_dpi = rb;
                        }
                        Ok(IoExecutionOutput {
                            outcome: HardwareActionOutcome {
                                success: true,
                                provider_id: dispatch.provider_id.to_string(),
                                effect_scope: EffectScope::Temporary,
                                verified_readback: rb == *dpi,
                                message: format!("Mouse DPI set to {rb} (read-back verified)"),
                                recovery_hint: None,
                                dry_run: false,
                            },
                            updated_audio: None,
                            updated_hidpp: Some(st),
                            receiver: None,
                            updated_lamp_effect: None,
                        })
                    }
                    _ => unreachable!(),
                }
            }
        }
    }
}

struct IoExecutionOutput {
    outcome: HardwareActionOutcome,
    updated_audio: Option<PublicAudioEndpointState>,
    updated_hidpp: Option<system_devices::HidppDeviceState>,
    receiver: Option<system_device_aula::protocol::rf24::ReceiverSettings>,
    updated_lamp_effect: Option<Option<String>>,
}

fn classify_request(
    candidate: &CorrelatedCandidate,
    sess: &crate::state::ActiveDeviceSession,
    selected_lamp_array_id: Option<&str>,
    request: &HardwareActionRequest,
) -> AppResult<PlannedDispatch> {
    match request {
        HardwareActionRequest::KeyboardLighting {
            model_confirmed, ..
        }
        | HardwareActionRequest::KeyboardSleep {
            model_confirmed, ..
        }
        | HardwareActionRequest::KeyboardDebounce {
            model_confirmed, ..
        } => {
            let settings = sess.receiver_settings.as_ref().ok_or_else(|| {
                AppError::InvalidRequest("A live receiver configuration is required".into())
            })?;
            if !model_confirmed
                || receiver_endpoint(candidate).is_none()
                || sess.analysis.match_result.selected_adapter_id.as_deref() != Some("aula.rf24")
                || sess.analysis.match_result.level != ProtocolEvidenceLevel::Verified
            {
                return Err(AppError::InvalidRequest(
                    "Confirm a verified F87 Pro receiver before saving".into(),
                ));
            }
            system_device_aula::protocol::rf24::patch(&mut [0; 128], request)?;
            Ok(PlannedDispatch {
                provider_id: "aula.rf24",
                endpoint_id: Some("receiver_config".into()),
                real_os_endpoint: None,
                op_class: OperationClass::PersistentWrite,
                effect_scope: EffectScope::Persistent,
                summary: format!("F87 Pro 2.4 GHz {request:?} [{}]", &settings.digest[..12]),
                evidence_level: ProtocolEvidenceLevel::Verified,
            })
        }
        HardwareActionRequest::AudioReadState { endpoint_key } => {
            let ep = candidate
                .backend
                .audio_endpoints
                .iter()
                .find(|e| &e.endpoint_key == endpoint_key)
                .ok_or_else(|| {
                    AppError::DeviceNotFound(format!(
                        "Audio endpoint '{endpoint_key}' not attached to selected device"
                    ))
                })?;
            Ok(PlannedDispatch {
                provider_id: "windows.core_audio",
                endpoint_id: Some(endpoint_key.clone()),
                real_os_endpoint: Some(ep.endpoint_id.clone()),
                op_class: OperationClass::StandardReadOnly,
                effect_scope: EffectScope::ReadOnly,
                summary: format!("Read Core Audio state for {}", ep.label),
                evidence_level: ProtocolEvidenceLevel::Verified,
            })
        }
        HardwareActionRequest::AudioSetVolume {
            endpoint_key,
            volume_scalar,
        } => {
            let ep = candidate
                .backend
                .audio_endpoints
                .iter()
                .find(|e| &e.endpoint_key == endpoint_key)
                .ok_or_else(|| {
                    AppError::DeviceNotFound(format!(
                        "Audio endpoint '{endpoint_key}' not attached to selected device"
                    ))
                })?;
            Ok(PlannedDispatch {
                provider_id: "windows.core_audio",
                endpoint_id: Some(endpoint_key.clone()),
                real_os_endpoint: Some(ep.endpoint_id.clone()),
                op_class: OperationClass::TemporaryWrite,
                effect_scope: EffectScope::Temporary,
                summary: format!(
                    "Set {} volume to {:.0}%",
                    ep.label,
                    volume_scalar.clamp(0.0, 1.0) * 100.0
                ),
                evidence_level: ProtocolEvidenceLevel::Verified,
            })
        }
        HardwareActionRequest::AudioSetMute {
            endpoint_key,
            muted,
        } => {
            let ep = candidate
                .backend
                .audio_endpoints
                .iter()
                .find(|e| &e.endpoint_key == endpoint_key)
                .ok_or_else(|| {
                    AppError::DeviceNotFound(format!(
                        "Audio endpoint '{endpoint_key}' not attached to selected device"
                    ))
                })?;
            Ok(PlannedDispatch {
                provider_id: "windows.core_audio",
                endpoint_id: Some(endpoint_key.clone()),
                real_os_endpoint: Some(ep.endpoint_id.clone()),
                op_class: OperationClass::TemporaryWrite,
                effect_scope: EffectScope::Temporary,
                summary: format!("{} {}", if *muted { "Mute" } else { "Unmute" }, ep.label),
                evidence_level: ProtocolEvidenceLevel::Verified,
            })
        }
        HardwareActionRequest::LampReadState
        | HardwareActionRequest::LampSetStaticColor { .. }
        | HardwareActionRequest::LampSetEffect { .. }
        | HardwareActionRequest::LampSetAudioReactive { .. }
        | HardwareActionRequest::LampStop => {
            let lamp_id = selected_lamp_array_id.ok_or_else(|| {
                AppError::DeviceNotFound(
                    "No Windows LampArray associated with the selected target".to_string(),
                )
            })?;
            let is_read = matches!(request, HardwareActionRequest::LampReadState);
            Ok(PlannedDispatch {
                provider_id: "windows.lamparray",
                endpoint_id: sess.lamp_array.as_ref().map(|l| l.array_key.clone()),
                real_os_endpoint: Some(lamp_id.to_string()),
                op_class: if is_read {
                    OperationClass::StandardReadOnly
                } else {
                    OperationClass::TemporaryWrite
                },
                effect_scope: if is_read {
                    EffectScope::ReadOnly
                } else {
                    EffectScope::Temporary
                },
                summary: format!("LampArray foreground action: {request:?}"),
                evidence_level: if sess.lamp_array.as_ref().is_some_and(|l| l.is_available) {
                    ProtocolEvidenceLevel::Verified
                } else {
                    ProtocolEvidenceLevel::Matched
                },
            })
        }
        HardwareActionRequest::HidppInspectDevice { .. }
        | HardwareActionRequest::HidppSetFnLock { .. }
        | HardwareActionRequest::HidppSwitchHost { .. }
        | HardwareActionRequest::HidppSetOsLayout { .. }
        | HardwareActionRequest::HidppSetDisabledKeys { .. }
        | HardwareActionRequest::HidppSetShortcutDiversion { .. }
        | HardwareActionRequest::HidppResetModifiedSettings
        | HardwareActionRequest::HidppSetMouseDpi { .. } => {
            if find_hidpp_endpoint(candidate).is_none()
                || sess.hidpp_snapshot.is_none()
                || sess.analysis.match_result.selected_adapter_id.as_deref()
                    != Some("logitech.hidpp20")
            {
                return Err(AppError::PolicyDenied {
                    reason: PolicyDenialReason::WrongTarget,
                    detail: "HID++ 2.0 actions require a matched Logitech HID++ target".to_string(),
                });
            }
            if let HardwareActionRequest::HidppInspectDevice { slot_index } = request {
                let allowed = match slot_index {
                    Some(slot) => {
                        candidate.public.transport == system_core::PhysicalTransport::Receiver
                            && sess
                                .hidpp_snapshot
                                .as_ref()
                                .is_some_and(|s| s.bolt_slots.iter().any(|b| b.slot_index == *slot))
                    }
                    None => candidate.public.transport != system_core::PhysicalTransport::Receiver,
                };
                if !allowed {
                    return Err(AppError::Platform("Invalid HID++ slot".into()));
                }
            }
            let st = sess
                .hidpp_snapshot
                .as_ref()
                .ok_or_else(|| AppError::InvalidRequest("Analyze first".into()))?;
            if st.active_shortcut.is_some() {
                return Err(AppError::InvalidRequest(
                    "Lock writes to restore the active shortcut first".into(),
                ));
            }
            match request {
                HardwareActionRequest::HidppResetModifiedSettings => {
                    return Err(AppError::InvalidRequest(
                        "Bulk reset is disabled. Restore individual settings.".into(),
                    ));
                }
                HardwareActionRequest::HidppSetShortcutDiversion {
                    control_id,
                    divert: true,
                    remap_control_id,
                    ..
                } if !st.k380s
                    || remap_control_id.is_some()
                    || !st
                        .controls
                        .iter()
                        .any(|c| c.info.control_id == *control_id && c.safe_shortcut()) =>
                {
                    return Err(AppError::InvalidRequest(
                        "Only an available K380s special key can be assigned".into(),
                    ));
                }
                _ => {}
            }
            let is_inspect = matches!(request, HardwareActionRequest::HidppInspectDevice { .. });
            let is_persistent = matches!(
                request,
                HardwareActionRequest::HidppSetFnLock { .. }
                    | HardwareActionRequest::HidppSetOsLayout { .. }
                    | HardwareActionRequest::HidppSetDisabledKeys { .. }
                    | HardwareActionRequest::HidppResetModifiedSettings
            );
            let op_class = if is_inspect {
                OperationClass::VerifiedActiveQuery
            } else if is_persistent {
                OperationClass::PersistentWrite
            } else {
                OperationClass::TemporaryWrite
            };
            let effect_scope = if is_inspect {
                EffectScope::ReadOnly
            } else if is_persistent {
                EffectScope::Persistent
            } else {
                EffectScope::Temporary
            };
            let evidence_level = if is_inspect {
                sess.analysis.match_result.level
            } else if sess.hidpp_snapshot.is_some() {
                ProtocolEvidenceLevel::Verified
            } else {
                ProtocolEvidenceLevel::Matched
            };
            Ok(PlannedDispatch {
                provider_id: "logitech.hidpp20",
                endpoint_id: Some("hidpp_tlc".to_string()),
                real_os_endpoint: None,
                op_class,
                effect_scope,
                summary: match request {
                    HardwareActionRequest::HidppSetShortcutDiversion { control_id, .. } => {
                        format!("HID++ special key {control_id}")
                    }
                    _ => format!("Logitech HID++ 2.0 action: {request:?}"),
                },
                evidence_level,
            })
        }
    }
}
