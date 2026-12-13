use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;
use system_app::{
    AppError, AppErrorDto, AppSnapshot, LegacyMigrationStatus, PublicSanitizedDiagnostic,
    SystemCoreApp,
};
use system_core::{
    HardwareActionOutcome, HardwareActionPlan, HardwareActionRequest, SessionGeneration,
    WriteApprovalToken,
};
use system_device_aula::{
    AulaDiagnosticsBundle, AulaErrorDto, AulaProfile, AulaStateSnapshot, CommandOutcome,
    CommandRequest, KeyPosition, ProfileStore, tkl_87_ansi_layout,
};
use system_devices::ProtocolProfile;
use tauri::{Emitter, Manager, RunEvent, State, Window};
use tracing::{debug, warn};

/// Background passive discovery cadence for hotplug / Bluetooth arrival detection.
const WATCH_INTERVAL: Duration = Duration::from_secs(4);

struct AppState {
    app: Arc<SystemCoreApp>,
    stop_watcher: Arc<AtomicBool>,
}

fn require_main_window(window: &Window) -> Result<(), AppErrorDto> {
    if window.label() != "main" {
        return Err(AppErrorDto {
            code: "unauthorized_window".to_string(),
            message: "IPC commands are restricted to the main SystemCore window".to_string(),
            recoverable: false,
        });
    }
    Ok(())
}

fn map_app_err(err: AppError) -> AppErrorDto {
    err.to_dto()
}

fn map_to_aula_err(err: AppError) -> AulaErrorDto {
    let dto = err.to_dto();
    AulaErrorDto {
        code: dto.code,
        message: dto.message,
        recoverable: dto.recoverable,
    }
}

async fn run_app_blocking<T, F>(state: &State<'_, AppState>, job: F) -> Result<T, AppErrorDto>
where
    T: Send + 'static,
    F: FnOnce(&SystemCoreApp) -> Result<T, AppError> + Send + 'static,
{
    let app = Arc::clone(&state.app);
    tauri::async_runtime::spawn_blocking(move || job(&app))
        .await
        .map_err(|err| AppErrorDto {
            code: "task_join_error".to_string(),
            message: err.to_string(),
            recoverable: true,
        })?
        .map_err(map_app_err)
}

async fn run_aula_blocking<T, F>(state: &State<'_, AppState>, job: F) -> Result<T, AulaErrorDto>
where
    T: Send + 'static,
    F: FnOnce(&SystemCoreApp) -> Result<T, AppError> + Send + 'static,
{
    let app = Arc::clone(&state.app);
    tauri::async_runtime::spawn_blocking(move || job(&app))
        .await
        .map_err(|err| AulaErrorDto {
            code: "task_join_error".to_string(),
            message: err.to_string(),
            recoverable: true,
        })?
        .map_err(map_to_aula_err)
}

fn app_state_signature(snap: &AppSnapshot) -> String {
    serde_json::json!({
        "revision": snap.revision,
        "generation": snap.session_generation,
        "radio": snap.bluetooth_radio_state,
        "devices": snap.discovered_devices.iter().map(|d| (&d.runtime_id,d.connected,d.battery_percent.value)).collect::<Vec<_>>(),
        "selected": snap.selected_device_id,
        "conn": snap.active_session.as_ref().map(|s| s.connection_state),
        "read_only": snap.active_session.as_ref().map(|s| s.read_only_mode),
        "errors": snap.discovery_errors.len(),
    })
    .to_string()
}

// ---------------------------------------------------------------------------
// Universal SystemCore App IPC Commands (thin client of `system-app`)
// ---------------------------------------------------------------------------

#[tauri::command]
async fn app_get_snapshot(
    window: Window,
    state: State<'_, AppState>,
) -> Result<AppSnapshot, AppErrorDto> {
    require_main_window(&window)?;
    run_app_blocking(&state, |app| app.snapshot()).await
}

#[tauri::command]
async fn app_discover_devices(
    window: Window,
    state: State<'_, AppState>,
    include_unpaired_bt: Option<bool>,
) -> Result<AppSnapshot, AppErrorDto> {
    require_main_window(&window)?;
    run_app_blocking(&state, move |app| app.discover_devices(include_unpaired_bt)).await
}

#[tauri::command]
async fn app_select_device(
    window: Window,
    state: State<'_, AppState>,
    runtime_id: String,
) -> Result<AppSnapshot, AppErrorDto> {
    require_main_window(&window)?;
    run_app_blocking(&state, move |app| app.select_device(&runtime_id)).await
}

#[tauri::command]
async fn app_analyze_selected(
    window: Window,
    state: State<'_, AppState>,
    allow_uncached_gatt: bool,
) -> Result<AppSnapshot, AppErrorDto> {
    require_main_window(&window)?;
    run_app_blocking(&state, move |app| {
        app.analyze_selected_device(allow_uncached_gatt)
    })
    .await
}

#[tauri::command]
async fn app_reconnect_selected(
    window: Window,
    state: State<'_, AppState>,
) -> Result<AppSnapshot, AppErrorDto> {
    require_main_window(&window)?;
    run_app_blocking(&state, |app| app.reconnect_selected()).await
}

#[tauri::command]
async fn app_forget_device(
    window: Window,
    state: State<'_, AppState>,
    binding_id: String,
) -> Result<AppSnapshot, AppErrorDto> {
    require_main_window(&window)?;
    run_app_blocking(&state, move |app| app.forget_device(&binding_id)).await
}

#[tauri::command]
async fn app_set_read_only(
    window: Window,
    state: State<'_, AppState>,
    read_only: bool,
    generation: Option<u64>,
) -> Result<AppSnapshot, AppErrorDto> {
    require_main_window(&window)?;
    run_app_blocking(&state, move |app| {
        app.set_read_only_mode(read_only, generation)
    })
    .await
}

#[tauri::command]
async fn app_cancel_operation(
    window: Window,
    state: State<'_, AppState>,
) -> Result<(), AppErrorDto> {
    require_main_window(&window)?;
    state.app.cancel_active().map_err(map_app_err)
}

#[tauri::command]
async fn app_export_sanitized_diagnostics(
    window: Window,
    state: State<'_, AppState>,
) -> Result<PublicSanitizedDiagnostic, AppErrorDto> {
    require_main_window(&window)?;
    run_app_blocking(&state, |app| app.export_sanitized_diagnostics()).await
}

#[tauri::command]
async fn app_list_local_profiles(
    window: Window,
    state: State<'_, AppState>,
) -> Result<Vec<ProtocolProfile>, AppErrorDto> {
    require_main_window(&window)?;
    run_app_blocking(&state, |app| app.list_local_profiles()).await
}

#[tauri::command]
async fn app_save_local_profile(
    window: Window,
    state: State<'_, AppState>,
    raw_json: String,
) -> Result<ProtocolProfile, AppErrorDto> {
    require_main_window(&window)?;
    run_app_blocking(&state, move |app| app.save_local_profile(&raw_json)).await
}

#[tauri::command]
async fn app_import_local_profile(
    window: Window,
    state: State<'_, AppState>,
    raw_json: String,
) -> Result<ProtocolProfile, AppErrorDto> {
    require_main_window(&window)?;
    run_app_blocking(&state, move |app| app.import_local_profile(&raw_json)).await
}

#[tauri::command]
async fn app_delete_local_profile(
    window: Window,
    state: State<'_, AppState>,
    profile_id: String,
) -> Result<(), AppErrorDto> {
    require_main_window(&window)?;
    run_app_blocking(&state, move |app| app.delete_local_profile(&profile_id)).await
}

#[tauri::command]
async fn app_get_migration_status(
    window: Window,
    state: State<'_, AppState>,
) -> Result<LegacyMigrationStatus, AppErrorDto> {
    require_main_window(&window)?;
    run_app_blocking(&state, |app| Ok(app.legacy_migration_status())).await
}

#[tauri::command]
async fn app_approve_legacy_migration(
    window: Window,
    state: State<'_, AppState>,
) -> Result<LegacyMigrationStatus, AppErrorDto> {
    require_main_window(&window)?;
    run_app_blocking(&state, |app| app.approve_legacy_migration()).await
}

#[tauri::command]
async fn app_plan_action(
    window: Window,
    state: State<'_, AppState>,
    target_id: String,
    generation: u64,
    request: HardwareActionRequest,
) -> Result<HardwareActionPlan, AppErrorDto> {
    require_main_window(&window)?;
    run_app_blocking(&state, move |app| {
        app.plan_action(&target_id, SessionGeneration(generation), &request)
    })
    .await
}

#[tauri::command]
async fn app_choose_shortcut_program(
    window: Window,
    state: State<'_, AppState>,
) -> Result<Option<(usize, String)>, AppErrorDto> {
    require_main_window(&window)?;
    run_app_blocking(&state, |app| app.choose_shortcut_program()).await
}
#[tauri::command]
#[allow(clippy::too_many_arguments)]
async fn app_execute_action(
    window: Window,
    state: State<'_, AppState>,
    target_id: String,
    generation: u64,
    expected_revision: Option<u64>,
    request: HardwareActionRequest,
    dry_run: bool,
    approval_token: Option<WriteApprovalToken>,
) -> Result<(HardwareActionOutcome, AppSnapshot), AppErrorDto> {
    require_main_window(&window)?;
    let (outcome, snap) = run_app_blocking(&state, move |app| {
        app.execute_action(
            &target_id,
            SessionGeneration(generation),
            expected_revision,
            request,
            dry_run,
            approval_token,
        )
    })
    .await?;
    let _ = window.emit("systemcore://state-changed", &snap);
    Ok((outcome, snap))
}

// ---------------------------------------------------------------------------
// Scoped AULA Compatibility IPC Commands (routed through `SystemCoreApp`)
// ---------------------------------------------------------------------------

#[tauri::command]
async fn get_snapshot(
    window: Window,
    state: State<'_, AppState>,
) -> Result<AulaStateSnapshot, AulaErrorDto> {
    if let Err(e) = require_main_window(&window) {
        return Err(AulaErrorDto {
            code: e.code,
            message: e.message,
            recoverable: e.recoverable,
        });
    }
    run_aula_blocking(&state, |app| {
        let aula = app.aula_service()?;
        Ok(aula.snapshot()?)
    })
    .await
}

#[tauri::command]
async fn refresh_hardware(
    window: Window,
    state: State<'_, AppState>,
) -> Result<AulaStateSnapshot, AulaErrorDto> {
    if let Err(e) = require_main_window(&window) {
        return Err(AulaErrorDto {
            code: e.code,
            message: e.message,
            recoverable: e.recoverable,
        });
    }
    run_aula_blocking(&state, |app| {
        let aula = app.aula_service()?;
        Ok(aula.refresh()?)
    })
    .await
}

#[tauri::command]
fn get_keyboard_layout(window: Window) -> Result<Vec<KeyPosition>, AulaErrorDto> {
    if let Err(e) = require_main_window(&window) {
        return Err(AulaErrorDto {
            code: e.code,
            message: e.message,
            recoverable: e.recoverable,
        });
    }
    Ok(tkl_87_ansi_layout())
}

#[tauri::command]
async fn execute_command(
    window: Window,
    state: State<'_, AppState>,
    request: CommandRequest,
    generation: Option<u64>,
) -> Result<CommandOutcome, AulaErrorDto> {
    if let Err(e) = require_main_window(&window) {
        return Err(AulaErrorDto {
            code: e.code,
            message: e.message,
            recoverable: e.recoverable,
        });
    }
    run_aula_blocking(&state, move |app| {
        let (outcome, _) = app.execute_aula_command(generation, request)?;
        Ok(outcome)
    })
    .await
}

#[tauri::command]
async fn set_read_only_mode(
    window: Window,
    state: State<'_, AppState>,
    read_only: bool,
    generation: Option<u64>,
) -> Result<AulaStateSnapshot, AulaErrorDto> {
    if let Err(e) = require_main_window(&window) {
        return Err(AulaErrorDto {
            code: e.code,
            message: e.message,
            recoverable: e.recoverable,
        });
    }
    run_aula_blocking(&state, move |app| {
        let snap = app.set_read_only_mode(read_only, generation)?;
        if let Some(aula_snap) = snap.active_session.and_then(|s| s.aula_snapshot) {
            return Ok(aula_snap);
        }
        let aula = app.aula_service()?;
        Ok(aula.snapshot()?)
    })
    .await
}

#[tauri::command]
async fn set_active_profile(
    window: Window,
    state: State<'_, AppState>,
    profile: AulaProfile,
) -> Result<AulaStateSnapshot, AulaErrorDto> {
    if let Err(e) = require_main_window(&window) {
        return Err(AulaErrorDto {
            code: e.code,
            message: e.message,
            recoverable: e.recoverable,
        });
    }
    run_aula_blocking(&state, move |app| {
        let aula = app.aula_service()?;
        Ok(aula.set_active_profile(profile)?)
    })
    .await
}

#[tauri::command]
async fn list_profiles(
    window: Window,
    state: State<'_, AppState>,
) -> Result<Vec<AulaProfile>, AulaErrorDto> {
    if let Err(e) = require_main_window(&window) {
        return Err(AulaErrorDto {
            code: e.code,
            message: e.message,
            recoverable: e.recoverable,
        });
    }
    run_aula_blocking(&state, |app| {
        let aula = app.aula_service()?;
        Ok(aula.store().list_profiles()?)
    })
    .await
}

#[tauri::command]
async fn save_profile(
    window: Window,
    state: State<'_, AppState>,
    profile: AulaProfile,
) -> Result<AulaProfile, AulaErrorDto> {
    if let Err(e) = require_main_window(&window) {
        return Err(AulaErrorDto {
            code: e.code,
            message: e.message,
            recoverable: e.recoverable,
        });
    }
    run_aula_blocking(&state, move |app| {
        let aula = app.aula_service()?;
        let saved = aula.store().save_profile(profile)?;
        let _ = aula.set_active_profile(saved.clone());
        Ok(saved)
    })
    .await
}

#[tauri::command]
async fn delete_profile(
    window: Window,
    state: State<'_, AppState>,
    id: String,
) -> Result<(), AulaErrorDto> {
    if let Err(e) = require_main_window(&window) {
        return Err(AulaErrorDto {
            code: e.code,
            message: e.message,
            recoverable: e.recoverable,
        });
    }
    run_aula_blocking(&state, move |app| {
        let aula = app.aula_service()?;
        Ok(aula.store().delete_profile(&id)?)
    })
    .await
}

#[tauri::command]
fn export_profile(window: Window, profile: AulaProfile) -> Result<String, AulaErrorDto> {
    if let Err(e) = require_main_window(&window) {
        return Err(AulaErrorDto {
            code: e.code,
            message: e.message,
            recoverable: e.recoverable,
        });
    }
    ProfileStore::export_profile_json(&profile).map_err(|e| e.to_dto())
}

#[tauri::command]
async fn import_profile(
    window: Window,
    state: State<'_, AppState>,
    json_text: String,
) -> Result<AulaProfile, AulaErrorDto> {
    if let Err(e) = require_main_window(&window) {
        return Err(AulaErrorDto {
            code: e.code,
            message: e.message,
            recoverable: e.recoverable,
        });
    }
    run_aula_blocking(&state, move |app| {
        let aula = app.aula_service()?;
        let imported = aula.store().import_profile_json(&json_text)?;
        let _ = aula.set_active_profile(imported.clone());
        Ok(imported)
    })
    .await
}

#[tauri::command]
async fn get_diagnostics(
    window: Window,
    state: State<'_, AppState>,
) -> Result<AulaDiagnosticsBundle, AulaErrorDto> {
    if let Err(e) = require_main_window(&window) {
        return Err(AulaErrorDto {
            code: e.code,
            message: e.message,
            recoverable: e.recoverable,
        });
    }
    run_aula_blocking(&state, |app| {
        let aula = app.aula_service()?;
        Ok(aula.diagnostics_bundle()?)
    })
    .await
}

#[tauri::command]
async fn export_diagnostics_json(
    window: Window,
    state: State<'_, AppState>,
) -> Result<String, AulaErrorDto> {
    if let Err(e) = require_main_window(&window) {
        return Err(AulaErrorDto {
            code: e.code,
            message: e.message,
            recoverable: e.recoverable,
        });
    }
    let bundle = get_diagnostics(window, state).await?;
    serde_json::to_string_pretty(&bundle).map_err(|e| AulaErrorDto {
        code: "serialization_error".to_string(),
        message: e.to_string(),
        recoverable: true,
    })
}

pub fn run() {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .try_init();

    let app_core = match SystemCoreApp::new_windows() {
        Ok(core) => Arc::new(core),
        Err(err) => {
            tracing::error!(error = %err, "Failed to initialize SystemCoreApp");
            return;
        }
    };
    let stop_watcher = Arc::new(AtomicBool::new(false));
    let watcher_app = Arc::clone(&app_core);
    let watcher_stop = Arc::clone(&stop_watcher);

    let app = tauri::Builder::default()
        .manage(AppState {
            app: app_core,
            stop_watcher,
        })
        .setup(move |app| {
            let handle = app.handle().clone();
            // Power view is the default special-key action.
            if let Some(main) = handle.get_webview_window("main") {
                watcher_app.register_shortcut_handler(move || {
                    let window = main.clone();
                    main.run_on_main_thread(move || {
                        let _ = window.unminimize();
                        let _ = window.show();
                        let _ = window.set_focus();
                        let _ = window.emit("systemcore://show-power", ());
                    })
                    .is_ok()
                });
            }
            // Passive discovery never arms a shortcut or replays writes.
            thread::spawn(move || {
                let mut last_signature = String::new();
                let mut last_tick = std::time::SystemTime::now();
                while !watcher_stop.load(Ordering::Relaxed) {
                    watcher_app.check_shortcut_session(
                        last_tick
                            .elapsed()
                            .map_or(true, |d| d > Duration::from_secs(10)),
                    );
                    last_tick = std::time::SystemTime::now();
                    let snapshot = match watcher_app.discover_devices(None) {
                        Ok(snap) => Some(snap),
                        Err(err) => {
                            warn!(error = %err, "Passive hardware discovery failed");
                            watcher_app.snapshot().ok()
                        }
                    };
                    if let Some(snap) = snapshot {
                        let sig = app_state_signature(&snap);
                        if sig != last_signature {
                            last_signature = sig;
                            debug!("Emitting SystemCore state update");
                            let _ = handle.emit("systemcore://state-changed", &snap);
                            if let Some(aula_snap) = snap
                                .active_session
                                .as_ref()
                                .and_then(|s| s.aula_snapshot.as_ref())
                            {
                                let _ = handle.emit("aula://state-changed", aula_snap);
                            }
                        }
                    }
                    let ticks = WATCH_INTERVAL.as_millis() / 100;
                    for _ in 0..ticks {
                        if watcher_stop.load(Ordering::Relaxed) {
                            return;
                        }
                        thread::sleep(Duration::from_millis(100));
                        if last_tick
                            .elapsed()
                            .map_or(true, |d| d > Duration::from_secs(10))
                        {
                            watcher_app.check_shortcut_session(true);
                        }
                        last_tick = std::time::SystemTime::now();
                    }
                }
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            app_get_snapshot,
            app_discover_devices,
            app_select_device,
            app_analyze_selected,
            app_reconnect_selected,
            app_forget_device,
            app_set_read_only,
            app_cancel_operation,
            app_export_sanitized_diagnostics,
            app_list_local_profiles,
            app_save_local_profile,
            app_import_local_profile,
            app_delete_local_profile,
            app_get_migration_status,
            app_approve_legacy_migration,
            app_plan_action,
            app_execute_action,
            app_choose_shortcut_program,
            get_snapshot,
            refresh_hardware,
            get_keyboard_layout,
            execute_command,
            set_read_only_mode,
            set_active_profile,
            list_profiles,
            save_profile,
            delete_profile,
            export_profile,
            import_profile,
            get_diagnostics,
            export_diagnostics_json,
        ])
        .build(tauri::generate_context!());

    let app = match app {
        Ok(app) => app,
        Err(err) => {
            tracing::error!(error = %err, "Failed to build Tauri desktop application");
            return;
        }
    };

    app.run(move |app_handle, event| {
        if matches!(event, RunEvent::ExitRequested { .. } | RunEvent::Exit) {
            let state = app_handle.state::<AppState>();
            state.stop_watcher.store(true, Ordering::Relaxed);
            let _ = state.app.cancel_active();
        }
    });
}
