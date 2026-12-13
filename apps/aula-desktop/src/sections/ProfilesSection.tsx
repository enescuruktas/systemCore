import { useState } from "react";
import { CapabilityBadge } from "../components/CapabilityBadge";
import { StateOriginBadge } from "../components/ProvenanceBadge";
import type {
  AulaCommand,
  AulaProfile,
  AulaStateSnapshot,
} from "../types/aula";

interface Props {
  snapshot: AulaStateSnapshot;
  profiles: AulaProfile[];
  dryRun: boolean;
  onSaveProfile: (profile: AulaProfile) => void;
  onSelectProfile: (profile: AulaProfile) => void;
  onDeleteProfile: (id: string) => void;
  onExportProfile: (profile: AulaProfile) => Promise<string>;
  onImportProfile: (jsonText: string) => Promise<void>;
  onRunCommand: (command: AulaCommand, confirmPersistent: boolean) => void;
  busy: boolean;
}

export function ProfilesSection({
  snapshot,
  profiles,
  dryRun,
  onSaveProfile,
  onSelectProfile,
  onDeleteProfile,
  onExportProfile,
  onImportProfile,
  onRunCommand,
  busy,
}: Props) {
  const [newName, setNewName] = useState(snapshot.active_profile.name);
  const [jsonBox, setJsonBox] = useState("");
  const [confirmRestore, setConfirmRestore] = useState(false);

  const backupCap = snapshot.capabilities.find(
    (c) => c.id === "verified_hardware_backup"
  );
  const hwProfilesCap = snapshot.capabilities.find(
    (c) => c.id === "hardware_profiles"
  );
  const backupId = snapshot.last_verified_hardware_backup_id ?? null;
  const backupAllowed = backupCap?.state.status === "supported";

  const handleSave = () => {
    const cleanName = newName.trim() || "Custom Local Profile";
    const id =
      cleanName
        .toLowerCase()
        .replace(/[^a-z0-9_-]+/g, "-")
        .replace(/^-|-$/g, "")
        .slice(0, 48) || "profile";
    onSaveProfile({
      ...snapshot.active_profile,
      id,
      name: cleanName,
      state_origin: "cached_local",
    });
  };

  const handleExport = async () => {
    const text = await onExportProfile(snapshot.active_profile);
    setJsonBox(text);
  };

  return (
    <>
      <div className="card">
        <div className="card-header">
          <div>
            <h2 className="card-title">Local Desktop Profiles (Atomic JSON)</h2>
            <p className="card-desc">
              Stored under %APPDATA%\SystemCore\aula\profiles\. Always tagged as CachedLocal and
              never misrepresented as verified hardware state.
            </p>
          </div>
          <StateOriginBadge origin={snapshot.active_profile.state_origin} />
        </div>

        <div className="row-actions">
          <input
            aria-label="Profile Name"
            className="input"
            value={newName}
            onChange={(e) => setNewName(e.target.value)}
            style={{ minWidth: 240 }}
          />
          <button
            type="button"
            className="btn btn-primary"
            onClick={handleSave}
            disabled={busy}
          >
            Save Active Draft Locally
          </button>
          <button type="button" className="btn" onClick={handleExport} disabled={busy}>
            Export Active Profile JSON
          </button>
        </div>

        <div className="table-wrap" style={{ marginTop: 14 }}>
          <table className="table">
            <thead>
              <tr>
                <th>Name</th>
                <th>ID</th>
                <th>Origin</th>
                <th>Updated</th>
                <th>Actions</th>
              </tr>
            </thead>
            <tbody>
              {profiles.length === 0 ? (
                <tr>
                  <td colSpan={5} className="card-desc">
                    No saved local profiles yet.
                  </td>
                </tr>
              ) : (
                profiles.map((p) => (
                  <tr key={p.id}>
                    <td>{p.name}</td>
                    <td className="mono">{p.id}</td>
                    <td>
                      <StateOriginBadge origin={p.state_origin} />
                    </td>
                    <td className="mono">{p.updated_at_utc}</td>
                    <td className="row-actions">
                      <button
                        type="button"
                        className="btn"
                        onClick={() => {
                          setNewName(p.name);
                          onSelectProfile(p);
                        }}
                      >
                        Load Draft
                      </button>
                      <button
                        type="button"
                        className="btn btn-danger"
                        onClick={() => onDeleteProfile(p.id)}
                      >
                        Delete
                      </button>
                    </td>
                  </tr>
                ))
              )}
            </tbody>
          </table>
        </div>
      </div>

      <div className="grid-2">
        <div className="card">
          <div className="card-header">
            <div>
              <h2 className="card-title">Verified Hardware Backup & Onboard Slots</h2>
              <p className="card-desc">
                Hardware backups require verified readback from keyboard memory.
              </p>
            </div>
            {backupCap && <CapabilityBadge state={backupCap.state} />}
          </div>

          <div className="field" style={{ gap: 10 }}>
            <div className="stat-tile">
              <div className="row-actions">
                <strong>Onboard Hardware Profiles</strong>
                {hwProfilesCap && <CapabilityBadge state={hwProfilesCap.state} />}
              </div>
              <span className="card-desc">{hwProfilesCap?.notes ?? ""}</span>
            </div>

            <div className="stat-tile">
              <span className="stat-label">Last Verified Hardware Backup ID</span>
              <span className="mono">{backupId ?? "None (not yet verified)"}</span>
            </div>

            <div className="row-actions">
              <button
                type="button"
                className="btn btn-primary"
                disabled={!backupAllowed || busy}
                onClick={() =>
                  onRunCommand({ kind: "create_verified_backup" }, false)
                }
              >
                {dryRun ? "Dry-Run Backup Plan" : "Read & Save Hardware Backup"}
              </button>

              <label className="row-actions" style={{ fontSize: "0.82rem" }}>
                <input
                  type="checkbox"
                  checked={confirmRestore}
                  onChange={(e) => setConfirmRestore(e.target.checked)}
                />
                Confirm restore
              </label>

              <button
                type="button"
                className="btn"
                disabled={
                  !backupAllowed ||
                  !backupId ||
                  (!confirmRestore && !dryRun) ||
                  (snapshot.read_only_mode && !dryRun) ||
                  busy
                }
                onClick={() =>
                  backupId &&
                  onRunCommand(
                    {
                      kind: "restore_verified_backup",
                      payload: { backup_id: backupId },
                    },
                    confirmRestore
                  )
                }
              >
                Restore Backup
              </button>
            </div>
          </div>
        </div>

        <div className="card">
          <div className="card-header">
            <div>
              <h2 className="card-title">Import / Export JSON</h2>
              <p className="card-desc">
                Schema-validated (schema_version=1, max 1 MiB). Imported configs are always marked
                CachedLocal.
              </p>
            </div>
          </div>
          <div className="field">
            <textarea
              aria-label="Profile JSON"
              className="textarea"
              placeholder="Paste exported profile JSON here to import..."
              value={jsonBox}
              onChange={(e) => setJsonBox(e.target.value)}
            />
          </div>
          <div className="row-actions" style={{ marginTop: 12 }}>
            <button
              type="button"
              className="btn btn-primary"
              disabled={!jsonBox.trim() || busy}
              onClick={() => onImportProfile(jsonBox)}
            >
              Validate & Import JSON
            </button>
          </div>
        </div>
      </div>
    </>
  );
}
