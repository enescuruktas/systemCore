use crate::error::{AppError, AppResult};
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use system_core::{DeviceCategory, PhysicalTransport, current_utc_rfc3339, sha256_hex};
use system_devices::{ProtocolProfile, parse_and_validate_profile_json};

pub const STORAGE_SCHEMA_VERSION: &str = "1.0.0";
pub const MAX_RECORD_BYTES: usize = 65_536;
pub const MAX_BACKUP_BYTES: usize = 524_288;

static TEMP_FILE_COUNTER: AtomicU64 = AtomicU64::new(1);

/// Remembered device selection binding. Never stores active hardware write authorization
/// or raw Bluetooth MAC addresses / physical serial numbers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeviceBindingRecord {
    pub schema_version: String,
    pub binding_id: String,
    pub display_label: String,
    pub transport: PhysicalTransport,
    pub category: DeviceCategory,
    pub vid: Option<u16>,
    pub pid: Option<u16>,
    pub preferred_profile_id: Option<String>,
    /// Opaque SHA-256 hash of the physical identity key (never raw path/MAC/serial).
    pub physical_key_hash: String,
    pub created_at_utc: String,
    pub last_seen_utc: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UserPreferences {
    pub schema_version: String,
    pub include_unpaired_bluetooth: bool,
    pub allow_uncached_gatt_on_analyze: bool,
    pub last_selected_binding_id: Option<String>,
}

impl Default for UserPreferences {
    fn default() -> Self {
        Self {
            schema_version: STORAGE_SCHEMA_VERSION.to_string(),
            include_unpaired_bluetooth: true,
            allow_uncached_gatt_on_analyze: false,
            last_selected_binding_id: None,
        }
    }
}

/// Hardware backup metadata & integrity-checked pages.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AppHardwareBackup {
    pub schema_version: String,
    pub backup_id: String,
    pub model: String,
    pub transport: PhysicalTransport,
    pub vid_pid: Option<String>,
    pub target_confirmed: bool,
    pub integrity_sha256: String,
    pub pages: Vec<String>,
    pub created_at_utc: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LegacyMigrationStatus {
    pub detected: bool,
    pub legacy_profile_count: usize,
    pub legacy_backup_count: usize,
    pub already_migrated: bool,
    pub approved_at_utc: Option<String>,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct MigrationMarker {
    schema_version: String,
    approved_at_utc: String,
    copied_profiles: usize,
    copied_backups: usize,
}

/// User-approved local executable pinned by SHA-256 hash for shortcut launch actions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ApprovedProgram {
    pub path: String,
    pub sha256: String,
}

/// Atomic, size-bounded local JSON persistence under `%LOCALAPPDATA%/SystemCore/`.
pub struct LocalAppStore {
    root: PathBuf,
    legacy_aula_root: Option<PathBuf>,
}

impl LocalAppStore {
    /// Resolves `%LOCALAPPDATA%\SystemCore` without silently falling back to roaming/temp paths.
    pub fn default_local_store() -> AppResult<Self> {
        let local_app_data = std::env::var_os("LOCALAPPDATA").ok_or_else(|| {
            AppError::Storage(
                "LOCALAPPDATA environment variable is unavailable; cannot resolve SystemCore local storage".to_string(),
            )
        })?;
        let root = PathBuf::from(local_app_data).join("SystemCore");
        let legacy_aula_root =
            std::env::var_os("APPDATA").map(|p| PathBuf::from(p).join("SystemCore").join("aula"));
        let store = Self {
            root,
            legacy_aula_root,
        };
        store.ensure_dirs()?;
        Ok(store)
    }

    pub fn with_root(root: PathBuf, legacy_aula_root: Option<PathBuf>) -> AppResult<Self> {
        let store = Self {
            root,
            legacy_aula_root,
        };
        store.ensure_dirs()?;
        Ok(store)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn ensure_dirs(&self) -> AppResult<()> {
        for sub in ["bindings", "profiles", "presets", "backups", "diagnostics"] {
            fs::create_dir_all(self.root.join(sub))
                .map_err(|e| AppError::Storage(format!("Failed to create '{sub}' dir: {e}")))?;
        }
        Ok(())
    }

    /// User-approved application paths pinned by SHA-256 for shortcut launch actions.
    pub fn load_programs(&self) -> Vec<ApprovedProgram> {
        read_bounded_string(&self.root.join("programs.json"), MAX_RECORD_BYTES)
            .ok()
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default()
    }
    pub fn save_programs(&self, programs: &[ApprovedProgram]) -> AppResult<()> {
        write_atomic_json(&self.root.join("programs.json"), &programs)
    }
    pub fn load_preferences(&self) -> AppResult<UserPreferences> {
        let path = self.root.join("preferences.json");
        if !path.exists() {
            return Ok(UserPreferences::default());
        }
        let raw = read_bounded_string(&path, MAX_RECORD_BYTES)?;
        serde_json::from_str(&raw)
            .map_err(|e| AppError::Storage(format!("Invalid preferences.json: {e}")))
    }

    pub fn save_preferences(&self, prefs: &UserPreferences) -> AppResult<()> {
        if prefs.schema_version != STORAGE_SCHEMA_VERSION {
            return Err(AppError::InvalidRequest(
                "Unsupported preferences schema_version".to_string(),
            ));
        }
        write_atomic_json(&self.root.join("preferences.json"), prefs)
    }

    pub fn list_bindings(&self) -> AppResult<Vec<DeviceBindingRecord>> {
        let dir = self.root.join("bindings");
        let mut out = Vec::new();
        for entry in fs::read_dir(&dir)
            .map_err(|e| AppError::Storage(format!("Failed to read bindings dir: {e}")))?
        {
            let entry = entry.map_err(|e| AppError::Storage(e.to_string()))?;
            let path = entry.path();
            if path.extension().and_then(|s| s.to_str()) != Some("json") {
                continue;
            }
            if let Ok(raw) = read_bounded_string(&path, MAX_RECORD_BYTES)
                && let Ok(rec) = serde_json::from_str::<DeviceBindingRecord>(&raw)
                && rec.schema_version == STORAGE_SCHEMA_VERSION
            {
                out.push(rec);
            }
        }
        out.sort_by(|a, b| b.last_seen_utc.cmp(&a.last_seen_utc));
        Ok(out)
    }

    pub fn save_binding(&self, record: &DeviceBindingRecord) -> AppResult<()> {
        validate_safe_id("binding_id", &record.binding_id)?;
        if record.schema_version != STORAGE_SCHEMA_VERSION {
            return Err(AppError::InvalidRequest(
                "Unsupported binding schema_version".to_string(),
            ));
        }
        let path = self
            .root
            .join("bindings")
            .join(format!("{}.json", record.binding_id));
        write_atomic_json(&path, record)
    }

    pub fn delete_binding(&self, binding_id: &str) -> AppResult<()> {
        validate_safe_id("binding_id", binding_id)?;
        let path = self
            .root
            .join("bindings")
            .join(format!("{binding_id}.json"));
        if path.exists() {
            fs::remove_file(&path)
                .map_err(|e| AppError::Storage(format!("Failed to remove binding: {e}")))?;
        }
        Ok(())
    }

    pub fn list_local_profiles(&self) -> AppResult<Vec<ProtocolProfile>> {
        let dir = self.root.join("profiles");
        let mut out = Vec::new();
        for entry in fs::read_dir(&dir)
            .map_err(|e| AppError::Storage(format!("Failed to read profiles dir: {e}")))?
        {
            let entry = entry.map_err(|e| AppError::Storage(e.to_string()))?;
            let path = entry.path();
            if path.extension().and_then(|s| s.to_str()) != Some("json") {
                continue;
            }
            if let Ok(raw) = read_bounded_string(&path, MAX_RECORD_BYTES)
                && let Ok(profile) = parse_and_validate_profile_json(&raw, false)
            {
                out.push(profile);
            }
        }
        out.sort_by(|a, b| a.profile_id.cmp(&b.profile_id));
        Ok(out)
    }

    pub fn save_local_profile(&self, raw_json: &str) -> AppResult<ProtocolProfile> {
        let profile = parse_and_validate_profile_json(raw_json, false)?;
        validate_safe_id("profile_id", &profile.profile_id)?;
        let path = self
            .root
            .join("profiles")
            .join(format!("{}.json", profile.profile_id));
        write_atomic_json(&path, &profile)?;
        Ok(profile)
    }

    pub fn save_validated_profile_struct(&self, profile: &ProtocolProfile) -> AppResult<()> {
        let json = serde_json::to_string_pretty(profile)
            .map_err(|e| AppError::Storage(format!("Failed to serialize profile: {e}")))?;
        let _ = self.save_local_profile(&json)?;
        Ok(())
    }

    pub fn delete_local_profile(&self, profile_id: &str) -> AppResult<()> {
        validate_safe_id("profile_id", profile_id)?;
        let path = self
            .root
            .join("profiles")
            .join(format!("{profile_id}.json"));
        if path.exists() {
            fs::remove_file(&path)
                .map_err(|e| AppError::Storage(format!("Failed to delete profile: {e}")))?;
        }
        Ok(())
    }

    pub fn save_backup(&self, mut backup: AppHardwareBackup) -> AppResult<AppHardwareBackup> {
        validate_safe_id("backup_id", &backup.backup_id)?;
        if backup.schema_version != STORAGE_SCHEMA_VERSION {
            return Err(AppError::InvalidRequest(
                "Unsupported backup schema_version".to_string(),
            ));
        }
        backup.integrity_sha256 = compute_backup_integrity(&backup);
        let path = self
            .root
            .join("backups")
            .join(format!("{}.json", backup.backup_id));
        write_atomic_json(&path, &backup)?;
        Ok(backup)
    }

    pub fn load_backup(&self, backup_id: &str) -> AppResult<AppHardwareBackup> {
        validate_safe_id("backup_id", backup_id)?;
        let path = self.root.join("backups").join(format!("{backup_id}.json"));
        let raw = read_bounded_string(&path, MAX_BACKUP_BYTES)?;
        let backup: AppHardwareBackup = serde_json::from_str(&raw)
            .map_err(|e| AppError::Storage(format!("Invalid backup JSON: {e}")))?;
        if backup.schema_version != STORAGE_SCHEMA_VERSION {
            return Err(AppError::Storage(
                "Unsupported backup schema_version".to_string(),
            ));
        }
        let expected_hash = compute_backup_integrity(&backup);
        if backup.integrity_sha256 != expected_hash {
            return Err(AppError::Storage(
                "Backup integrity SHA-256 verification failed; refusing restore".to_string(),
            ));
        }
        Ok(backup)
    }

    /// Inspects `%APPDATA%/SystemCore/aula` strictly read-only without modifying or deleting anything.
    pub fn inspect_legacy_migration(&self) -> LegacyMigrationStatus {
        let marker_path = self.root.join("migration_state.json");
        let marker = if marker_path.exists() {
            read_bounded_string(&marker_path, MAX_RECORD_BYTES)
                .ok()
                .and_then(|s| serde_json::from_str::<MigrationMarker>(&s).ok())
        } else {
            None
        };

        let Some(legacy_root) = &self.legacy_aula_root else {
            return LegacyMigrationStatus {
                detected: false,
                legacy_profile_count: 0,
                legacy_backup_count: 0,
                already_migrated: marker.is_some(),
                approved_at_utc: marker.map(|m| m.approved_at_utc),
                notes: vec!["APPDATA not set; no legacy AULA store checked.".to_string()],
            };
        };

        let profiles_dir = legacy_root.join("profiles");
        let backups_dir = legacy_root.join("backups");
        let profile_count = count_json_files(&profiles_dir);
        let backup_count = count_json_files(&backups_dir);
        let detected = profile_count > 0 || backup_count > 0;

        LegacyMigrationStatus {
            detected,
            legacy_profile_count: profile_count,
            legacy_backup_count: backup_count,
            already_migrated: marker.is_some(),
            approved_at_utc: marker.as_ref().map(|m| m.approved_at_utc.clone()),
            notes: if detected {
                vec![
                    "Legacy AULA data detected. Migration is non-destructive and requires explicit user approval.".to_string(),
                    "Migrated backups remain locked (target_confirmed=false) until confirmed against the physical keyboard.".to_string(),
                ]
            } else {
                vec!["No legacy AULA profiles or backups found.".to_string()]
            },
        }
    }

    /// Non-destructive, opt-in migration of legacy `%APPDATA%/SystemCore/aula` files into
    /// `%LOCALAPPDATA%/SystemCore/`. Never deletes original files.
    pub fn approve_legacy_migration(&self) -> AppResult<LegacyMigrationStatus> {
        let Some(legacy_root) = &self.legacy_aula_root else {
            return Ok(self.inspect_legacy_migration());
        };

        let mut copied_profiles = 0usize;
        let legacy_profiles = legacy_root.join("profiles");
        if legacy_profiles.is_dir()
            && let Ok(entries) = fs::read_dir(&legacy_profiles)
        {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().and_then(|s| s.to_str()) != Some("json") {
                    continue;
                }
                if let Some(stem) = path.file_stem().and_then(|s| s.to_str())
                    && validate_safe_id("legacy_profile", stem).is_ok()
                    && let Ok(raw) = read_bounded_string(&path, MAX_RECORD_BYTES)
                    && serde_json::from_str::<serde_json::Value>(&raw).is_ok()
                {
                    let dest = self
                        .root
                        .join("presets")
                        .join(format!("legacy_{stem}.json"));
                    write_atomic_bytes(&dest, raw.as_bytes())?;
                    copied_profiles += 1;
                }
            }
        }

        let mut copied_backups = 0usize;
        let legacy_backups = legacy_root.join("backups");
        if legacy_backups.is_dir()
            && let Ok(entries) = fs::read_dir(&legacy_backups)
        {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().and_then(|s| s.to_str()) != Some("json") {
                    continue;
                }
                if let Some(stem) = path.file_stem().and_then(|s| s.to_str())
                    && validate_safe_id("legacy_backup", stem).is_ok()
                    && let Ok(raw) = read_bounded_string(&path, MAX_BACKUP_BYTES)
                    && let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw)
                {
                    let pages: Vec<String> = val
                        .get("raw_pages_hex")
                        .and_then(|v| v.as_array())
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|x| x.as_str().map(ToString::to_string))
                                .collect()
                        })
                        .unwrap_or_default();
                    let backup = AppHardwareBackup {
                        schema_version: STORAGE_SCHEMA_VERSION.to_string(),
                        backup_id: format!("legacy_{stem}"),
                        model: "AULA F87 Pro (Legacy)".to_string(),
                        transport: PhysicalTransport::Usb,
                        vid_pid: Some("258A:010C".to_string()),
                        target_confirmed: false,
                        integrity_sha256: String::new(),
                        pages,
                        created_at_utc: current_utc_rfc3339(),
                    };
                    let _ = self.save_backup(backup)?;
                    copied_backups += 1;
                }
            }
        }

        let marker = MigrationMarker {
            schema_version: STORAGE_SCHEMA_VERSION.to_string(),
            approved_at_utc: current_utc_rfc3339(),
            copied_profiles,
            copied_backups,
        };
        write_atomic_json(&self.root.join("migration_state.json"), &marker)?;
        Ok(self.inspect_legacy_migration())
    }
}

pub fn compute_backup_integrity(backup: &AppHardwareBackup) -> String {
    let mut payload = format!(
        "{}|{}|{}|{:?}|{}",
        backup.schema_version,
        backup.backup_id,
        backup.model,
        backup.transport,
        backup.vid_pid.as_deref().unwrap_or("")
    );
    for page in &backup.pages {
        payload.push('|');
        payload.push_str(page);
    }
    sha256_hex(payload.as_bytes())
}

pub fn validate_safe_id(field: &str, value: &str) -> AppResult<()> {
    if value.is_empty()
        || value.len() > 64
        || value.contains("..")
        || !value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
    {
        return Err(AppError::InvalidRequest(format!(
            "Invalid {field}: must be 1..64 safe characters [a-zA-Z0-9._-]"
        )));
    }
    Ok(())
}

fn count_json_files(dir: &Path) -> usize {
    if !dir.is_dir() {
        return 0;
    }
    fs::read_dir(dir)
        .map(|entries| {
            entries
                .flatten()
                .filter(|e| e.path().extension().and_then(|s| s.to_str()) == Some("json"))
                .count()
        })
        .unwrap_or(0)
}

fn read_bounded_string(path: &Path, max_bytes: usize) -> AppResult<String> {
    let meta = fs::metadata(path)
        .map_err(|e| AppError::Storage(format!("Failed to stat {}: {e}", path.display())))?;
    if meta.len() > max_bytes as u64 {
        return Err(AppError::Storage(format!(
            "File exceeds max size limit ({max_bytes} bytes)"
        )));
    }
    fs::read_to_string(path)
        .map_err(|e| AppError::Storage(format!("Failed to read {}: {e}", path.display())))
}

fn write_atomic_json<T: Serialize>(path: &Path, value: &T) -> AppResult<()> {
    let json = serde_json::to_string_pretty(value)
        .map_err(|e| AppError::Storage(format!("Failed to serialize JSON: {e}")))?;
    write_atomic_bytes(path, json.as_bytes())
}

fn write_atomic_bytes(path: &Path, bytes: &[u8]) -> AppResult<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| AppError::Storage(format!("Failed to create parent dir: {e}")))?;
    }
    let counter = TEMP_FILE_COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp_name = format!(
        "{}.tmp.{}.{}",
        path.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("record"),
        std::process::id(),
        counter
    );
    let tmp_path = path.with_file_name(tmp_name);
    {
        let mut file = File::create(&tmp_path)
            .map_err(|e| AppError::Storage(format!("Failed to create temp file: {e}")))?;
        file.write_all(bytes)
            .map_err(|e| AppError::Storage(format!("Failed to write temp file: {e}")))?;
        file.sync_all()
            .map_err(|e| AppError::Storage(format!("Failed to flush temp file: {e}")))?;
    }
    if path.exists() {
        let _ = fs::remove_file(path);
    }
    fs::rename(&tmp_path, path)
        .map_err(|e| AppError::Storage(format!("Failed to finalize atomic write: {e}")))?;
    Ok(())
}
