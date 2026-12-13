use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};
use system_device_aula::{
    AulaDiagnosticsBundle, AulaError, AulaErrorDto, AulaProfile, AulaService, AulaStateSnapshot,
    CommandOutcome, CommandRequest, KeyPosition, ProfileStore, tkl_87_ansi_layout,
};
use tauri::{Emitter, Manager, RunEvent, State};
use tracing::{debug, warn};

/// Background discovery cadence for hotplug / device-replacement detection.
const WATCH_INTERVAL: Duration = Duration::from_secs(3);
/// Upper bound the first `get_snapshot` waits for the initial discovery + identity verification.
const INITIAL_SYNC_TIMEOUT: Duration = Duration::from_secs(15);

struct AppState {
    service: Arc<AulaService>,
    stop_watcher: Arc<AtomicBool>,
}

fn map_err(err: AulaError) -> AulaErrorDto {
    err.to_dto()
}

/// Runs a blocking hardware/storage job off the UI thread. All HID access is serialized inside
/// `AulaService`, so concurrent IPC calls can never interleave HID transfers.
async fn run_blocking<T, F>(state: &State<'_, AppState>, job: F) -> Result<T, AulaErrorDto>
where
    T: Send + 'static,
    F: FnOnce(&AulaService) -> Result<T, AulaError> + Send + 'static,
{
    let service = Arc::clone(&state.service);
    tauri::async_runtime::spawn_blocking(move || job(&service))
        .await
        .map_err(|err| AulaErrorDto {
            code: "task_join_error".to_string(),
            message: err.to_string(),
            recoverable: true,
        })?
        .map_err(map_err)
}

/// Fields that define "the UI must be told"; excludes per-poll timestamps and draft edits so the
/// watcher never spams identical state nor clobbers in-progress local drafts.
fn state_signature(snap: &AulaStateSnapshot) -> String {
    let o = &snap.overview;
    serde_json::json!({
        "initialized": snap.initialized,
        "session": snap.session,
        "connection_state": o.connection_state,
        "connection_mode": o.connection_mode,
        "identity": o.identity_status,
        "vid_pid": o.vid_pid,
        "product": o.product,
        "serial": o.serial_number,
        "container": o.container_id,
        "firmware_note": o.firmware_version.note,
        "polling_hz": o.polling_rate_hz.value,
        "battery": o.battery_percent.value,
        "channels": o.channels,
        "capabilities": snap.capabilities,
        "read_only": snap.read_only_mode,
        "reactive": snap.reactive_mode,
        "backup": snap.last_verified_hardware_backup_id,
        "audit_len": snap.audit_log.len(),
        "profile_origin": snap.active_profile.state_origin,
        "profile_updated": snap.active_profile.updated_at_utc,
    })
    .to_string()
}

/// Returns the current snapshot, waiting (bounded) for the very first discovery/verification pass
/// so the UI never renders a pre-initialization placeholder as if it were device state.
#[tauri::command]
async fn get_snapshot(state: State<'_, AppState>) -> Result<AulaStateSnapshot, AulaErrorDto> {
    run_blocking(&state, |service| {
        let deadline = Instant::now() + INITIAL_SYNC_TIMEOUT;
        loop {
            let snap = service.snapshot()?;
            if snap.initialized || Instant::now() >= deadline {
                return Ok(snap);
            }
            thread::sleep(Duration::from_millis(50));
        }
    })
    .await
}

#[tauri::command]
async fn refresh_hardware(state: State<'_, AppState>) -> Result<AulaStateSnapshot, AulaErrorDto> {
    run_blocking(&state, |service| service.refresh()).await
}

#[tauri::command]
fn get_keyboard_layout() -> Vec<KeyPosition> {
    tkl_87_ansi_layout()
}

#[tauri::command]
async fn execute_command(
    state: State<'_, AppState>,
    request: CommandRequest,
) -> Result<CommandOutcome, AulaErrorDto> {
    run_blocking(&state, move |service| service.execute(request)).await
}

#[tauri::command]
async fn set_read_only_mode(
    state: State<'_, AppState>,
    read_only: bool,
) -> Result<AulaStateSnapshot, AulaErrorDto> {
    run_blocking(&state, move |service| service.set_read_only_mode(read_only)).await
}

#[tauri::command]
async fn set_active_profile(
    state: State<'_, AppState>,
    profile: AulaProfile,
) -> Result<AulaStateSnapshot, AulaErrorDto> {
    run_blocking(&state, move |service| service.set_active_profile(profile)).await
}

#[tauri::command]
async fn list_profiles(state: State<'_, AppState>) -> Result<Vec<AulaProfile>, AulaErrorDto> {
    run_blocking(&state, |service| service.store().list_profiles()).await
}

#[tauri::command]
async fn save_profile(
    state: State<'_, AppState>,
    profile: AulaProfile,
) -> Result<AulaProfile, AulaErrorDto> {
    run_blocking(&state, move |service| {
        let saved = service.store().save_profile(profile)?;
        let _ = service.set_active_profile(saved.clone());
        Ok(saved)
    })
    .await
}

#[tauri::command]
async fn delete_profile(state: State<'_, AppState>, id: String) -> Result<(), AulaErrorDto> {
    run_blocking(&state, move |service| service.store().delete_profile(&id)).await
}

#[tauri::command]
fn export_profile(profile: AulaProfile) -> Result<String, AulaErrorDto> {
    ProfileStore::export_profile_json(&profile).map_err(map_err)
}

#[tauri::command]
async fn import_profile(
    state: State<'_, AppState>,
    json_text: String,
) -> Result<AulaProfile, AulaErrorDto> {
    run_blocking(&state, move |service| {
        let imported = service.store().import_profile_json(&json_text)?;
        let _ = service.set_active_profile(imported.clone());
        Ok(imported)
    })
    .await
}

#[tauri::command]
async fn get_diagnostics(
    state: State<'_, AppState>,
) -> Result<AulaDiagnosticsBundle, AulaErrorDto> {
    run_blocking(&state, |service| service.diagnostics_bundle()).await
}

#[tauri::command]
async fn export_diagnostics_json(state: State<'_, AppState>) -> Result<String, AulaErrorDto> {
    let bundle = run_blocking(&state, |service| service.diagnostics_bundle()).await?;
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

    let service = Arc::new(AulaService::new_windows());
    let stop_watcher = Arc::new(AtomicBool::new(false));

    let watcher_service = Arc::clone(&service);
    let watcher_stop = Arc::clone(&stop_watcher);

    let app = tauri::Builder::default()
        .manage(AppState {
            service,
            stop_watcher,
        })
        .setup(move |app| {
            let handle = app.handle().clone();
            // Single discovery/verification loop for the whole process: the first pass starts
            // immediately (startup), later passes detect reconnection and device replacement.
            thread::spawn(move || {
                let mut last_signature = String::new();
                let mut first_pass = true;
                while !watcher_stop.load(Ordering::Relaxed) {
                    let outcome = if first_pass {
                        watcher_service.refresh()
                    } else {
                        watcher_service.poll()
                    };
                    first_pass = false;
                    let snapshot = match outcome {
                        Ok(snap) => Some(snap),
                        Err(err) => {
                            warn!(error = %err, "Background hardware discovery failed");
                            watcher_service.snapshot().ok()
                        }
                    };
                    if let Some(snap) = snapshot {
                        let sig = state_signature(&snap);
                        if sig != last_signature {
                            last_signature = sig;
                            debug!("Emitting AULA state update");
                            let _ = handle.emit("aula://state-changed", &snap);
                        }
                    }
                    let ticks = WATCH_INTERVAL.as_millis() / 100;
                    for _ in 0..ticks {
                        if watcher_stop.load(Ordering::Relaxed) {
                            return;
                        }
                        thread::sleep(Duration::from_millis(100));
                    }
                }
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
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
        if matches!(event, RunEvent::Exit) {
            let state = app_handle.state::<AppState>();
            state.stop_watcher.store(true, Ordering::Relaxed);
        }
    });
}
