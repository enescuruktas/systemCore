use crate::error::{AulaError, AulaResult};
use crate::model::{
    AulaProfile, HardwareBackupRecord, KeymapConfig, LightingConfig, PowerConfig, SideLightConfig,
    StateOrigin,
};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use system_core::telemetry::current_utc_rfc3339;

/// Current JSON schema version for persisted AULA desktop profiles and hardware backups.
pub const PROFILE_SCHEMA_VERSION: u32 = 1;

/// Maximum JSON import size (1 MiB) to guard against malformed/huge files.
pub const MAX_IMPORT_BYTES: usize = 1_048_576;

/// Atomic, schema-validated local storage for AULA profiles and verified hardware backups.
///
/// Lazy by design: never creates directories or writes files until an explicit save/import/backup
/// operation is invoked.
#[derive(Debug, Clone)]
pub struct ProfileStore {
    root_dir: PathBuf,
}

impl ProfileStore {
    /// Creates a store rooted at `%APPDATA%\SystemCore\aula` (with a safe fallback if unset).
    pub fn default_user_store() -> Self {
        let base = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        Self {
            root_dir: base.join("SystemCore").join("aula"),
        }
    }

    /// Creates a store rooted at an explicit directory (ideal for tests and isolated runs).
    pub fn with_root(root_dir: impl Into<PathBuf>) -> Self {
        Self {
            root_dir: root_dir.into(),
        }
    }

    pub fn root_dir(&self) -> &Path {
        &self.root_dir
    }

    fn profiles_dir(&self) -> PathBuf {
        self.root_dir.join("profiles")
    }

    fn backups_dir(&self) -> PathBuf {
        self.root_dir.join("backups")
    }

    pub fn default_template_profile() -> AulaProfile {
        AulaProfile {
            schema_version: PROFILE_SCHEMA_VERSION,
            id: "default-local".to_string(),
            name: "Default Local Draft".to_string(),
            state_origin: StateOrigin::DefaultTemplate,
            lighting: LightingConfig::default(),
            side_light: SideLightConfig::default(),
            per_key: Vec::new(),
            keymap: KeymapConfig::default(),
            macros: Vec::new(),
            power: PowerConfig::default(),
            updated_at_utc: current_utc_rfc3339(),
        }
    }

    /// Lists all saved local profiles cleanly without creating directories if none exist yet.
    pub fn list_profiles(&self) -> AulaResult<Vec<AulaProfile>> {
        let dir = self.profiles_dir();
        if !dir.is_dir() {
            return Ok(Vec::new());
        }
        let mut profiles = Vec::new();
        let entries = fs::read_dir(&dir).map_err(|e| {
            AulaError::StorageError(format!("Failed reading {}: {e}", dir.display()))
        })?;
        for entry in entries {
            let entry = entry.map_err(|e| AulaError::StorageError(e.to_string()))?;
            let path = entry.path();
            if path.extension().and_then(|s| s.to_str()) != Some("json") {
                continue;
            }
            let text = fs::read_to_string(&path).map_err(|e| {
                AulaError::StorageError(format!("Failed reading {}: {e}", path.display()))
            })?;
            let profile: AulaProfile = serde_json::from_str(&text).map_err(|e| {
                AulaError::StorageError(format!("Invalid profile {}: {e}", path.display()))
            })?;
            profiles.push(profile);
        }
        profiles.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(profiles)
    }

    /// Saves a local profile atomically, marking `state_origin` as `CachedLocal` if not already.
    pub fn save_profile(&self, mut profile: AulaProfile) -> AulaResult<AulaProfile> {
        let safe_id = sanitize_id(&profile.id)?;
        profile.id = safe_id.clone();
        profile.schema_version = PROFILE_SCHEMA_VERSION;
        profile.state_origin = StateOrigin::CachedLocal;
        profile.updated_at_utc = current_utc_rfc3339();
        if profile.name.trim().is_empty() {
            return Err(AulaError::ValidationError(
                "Profile name cannot be empty".to_string(),
            ));
        }

        let dir = self.profiles_dir();
        fs::create_dir_all(&dir).map_err(|e| {
            AulaError::StorageError(format!("Failed creating {}: {e}", dir.display()))
        })?;
        let target = dir.join(format!("{safe_id}.json"));
        let json = serde_json::to_string_pretty(&profile)
            .map_err(|e| AulaError::StorageError(e.to_string()))?;
        atomic_write_string(&target, &json)?;
        Ok(profile)
    }

    pub fn delete_profile(&self, id: &str) -> AulaResult<()> {
        let safe_id = sanitize_id(id)?;
        let target = self.profiles_dir().join(format!("{safe_id}.json"));
        if !target.is_file() {
            return Err(AulaError::StorageError(format!(
                "Profile '{safe_id}' not found"
            )));
        }
        fs::remove_file(&target)
            .map_err(|e| AulaError::StorageError(format!("Failed deleting profile: {e}")))
    }

    /// Serializes a profile to JSON string for safe export.
    pub fn export_profile_json(profile: &AulaProfile) -> AulaResult<String> {
        serde_json::to_string_pretty(profile).map_err(|e| AulaError::StorageError(e.to_string()))
    }

    /// Parses and validates an imported profile JSON string, forcing `CachedLocal` provenance.
    pub fn import_profile_json(&self, json_text: &str) -> AulaResult<AulaProfile> {
        if json_text.len() > MAX_IMPORT_BYTES {
            return Err(AulaError::ValidationError(format!(
                "Import JSON exceeds {} bytes limit",
                MAX_IMPORT_BYTES
            )));
        }
        let mut profile: AulaProfile = serde_json::from_str(json_text)
            .map_err(|e| AulaError::ValidationError(format!("Invalid profile JSON: {e}")))?;
        if profile.schema_version != PROFILE_SCHEMA_VERSION {
            return Err(AulaError::ValidationError(format!(
                "Unsupported profile schema_version {} (expected {})",
                profile.schema_version, PROFILE_SCHEMA_VERSION
            )));
        }
        profile.state_origin = StateOrigin::CachedLocal;
        self.save_profile(profile)
    }

    /// Persists a strictly verified hardware backup (refuses cached/template data).
    pub fn save_verified_backup(&self, backup: &HardwareBackupRecord) -> AulaResult<()> {
        if backup.origin != StateOrigin::VerifiedHardware || backup.raw_pages_hex.is_empty() {
            return Err(AulaError::BackupRequired(
                "Refusing to persist non-hardware-verified state as hardware backup".to_string(),
            ));
        }
        let safe_id = sanitize_id(&backup.id)?;
        let dir = self.backups_dir();
        fs::create_dir_all(&dir).map_err(|e| {
            AulaError::StorageError(format!("Failed creating {}: {e}", dir.display()))
        })?;
        let target = dir.join(format!("{safe_id}.json"));
        let json = serde_json::to_string_pretty(backup)
            .map_err(|e| AulaError::StorageError(e.to_string()))?;
        atomic_write_string(&target, &json)
    }

    pub fn load_verified_backup(&self, id: &str) -> AulaResult<HardwareBackupRecord> {
        let safe_id = sanitize_id(id)?;
        let target = self.backups_dir().join(format!("{safe_id}.json"));
        if !target.is_file() {
            return Err(AulaError::BackupRequired(format!(
                "Verified hardware backup '{safe_id}' not found"
            )));
        }
        let text = fs::read_to_string(&target)
            .map_err(|e| AulaError::StorageError(format!("Failed reading backup: {e}")))?;
        let backup: HardwareBackupRecord = serde_json::from_str(&text)
            .map_err(|e| AulaError::StorageError(format!("Invalid backup JSON: {e}")))?;
        if backup.origin != StateOrigin::VerifiedHardware {
            return Err(AulaError::BackupRequired(
                "Stored backup record lacks VerifiedHardware origin".to_string(),
            ));
        }
        Ok(backup)
    }
}

fn sanitize_id(raw: &str) -> AulaResult<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 64 {
        return Err(AulaError::ValidationError(
            "Identifier must be 1..=64 characters".to_string(),
        ));
    }
    if !trimmed
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(AulaError::ValidationError(format!(
            "Identifier '{trimmed}' contains disallowed characters (allowed: A-Z, a-z, 0-9, -, _)"
        )));
    }
    Ok(trimmed.to_string())
}

fn atomic_write_string(target: &Path, content: &str) -> AulaResult<()> {
    let Some(parent) = target.parent() else {
        return Err(AulaError::StorageError(
            "Target path has no parent directory".to_string(),
        ));
    };
    let file_name = target
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("data.json");
    let tmp_path = parent.join(format!(".{file_name}.tmp"));

    {
        let mut file = fs::File::create(&tmp_path).map_err(|e| {
            AulaError::StorageError(format!(
                "Failed creating temp file {}: {e}",
                tmp_path.display()
            ))
        })?;
        file.write_all(content.as_bytes()).map_err(|e| {
            AulaError::StorageError(format!(
                "Failed writing temp file {}: {e}",
                tmp_path.display()
            ))
        })?;
        file.sync_all().map_err(|e| {
            AulaError::StorageError(format!(
                "Failed syncing temp file {}: {e}",
                tmp_path.display()
            ))
        })?;
    }

    fs::rename(&tmp_path, target).map_err(|e| {
        let _ = fs::remove_file(&tmp_path);
        AulaError::StorageError(format!(
            "Failed renaming {} -> {}: {e}",
            tmp_path.display(),
            target.display()
        ))
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_path_traversal_ids_and_cached_backups() {
        let temp_root = std::env::temp_dir().join("systemcore_aula_storage_test");
        let _ = fs::remove_dir_all(&temp_root);
        let store = ProfileStore::with_root(&temp_root);

        let mut bad = ProfileStore::default_template_profile();
        bad.id = "../escape".into();
        assert!(store.save_profile(bad).is_err());

        assert!(
            HardwareBackupRecord::from_verified_pages(
                "fake",
                "2026-12-13T00:00:00Z",
                "258A:010C",
                None,
                vec!["06 00".into()],
                StateOrigin::CachedLocal
            )
            .is_err()
        );

        let _ = fs::remove_dir_all(&temp_root);
    }
}
