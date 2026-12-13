import { useState } from "react";
import type { LegacyMigrationStatus, ProtocolProfile } from "../../types/systemcore";

interface Props {
  profiles: ProtocolProfile[];
  migration: LegacyMigrationStatus;
  busy: boolean;
  onImportProfile: (rawJson: string) => void;
  onDeleteProfile: (profileId: string) => void;
  onApproveMigration: () => void;
}

export function LocalProfilesPanel({
  profiles,
  migration,
  busy,
  onImportProfile,
  onDeleteProfile,
  onApproveMigration,
}: Props) {
  const [importText, setImportText] = useState("");

  return (
    <>
      {migration.detected && !migration.already_migrated && (
        <div className="card">
          <div className="card-header">
            <div>
              <h3 className="card-title">Legacy AULA Data Detected</h3>
              <p className="card-desc">
                Found {migration.legacy_profile_count} profile(s) and{" "}
                {migration.legacy_backup_count} backup(s) under{" "}
                <code>%APPDATA%/SystemCore/aula</code>. Migration is non-destructive and
                keeps original files untouched.
              </p>
            </div>
            <button
              type="button"
              className="btn btn-primary"
              disabled={busy}
              onClick={onApproveMigration}
            >
              Approve Non-Destructive Copy
            </button>
          </div>
        </div>
      )}

      <div className="card">
        <div className="card-header">
          <div>
            <h2 className="card-title">Local Device Profiles (%LOCALAPPDATA%/SystemCore)</h2>
            <p className="card-desc">
              Unsigned local profiles may customize labels, layout, and standard reads.
              They cannot grant manufacturer write permissions.
            </p>
          </div>
        </div>

        {profiles.length === 0 ? (
          <p className="card-desc">No local profiles saved yet. Analyze a device to generate one.</p>
        ) : (
          <div className="cap-list">
            {profiles.map((p) => (
              <div key={p.profile_id} className="cap-row">
                <div>
                  <strong>{p.display_name}</strong>{" "}
                  <span className="chip">{p.transport}</span>
                  <div className="card-desc">
                    <code>{p.profile_id}</code> · adapter: <code>{p.adapter_id}</code>
                  </div>
                </div>
                <button
                  type="button"
                  className="btn btn-sm"
                  disabled={busy}
                  onClick={() => onDeleteProfile(p.profile_id)}
                >
                  Delete
                </button>
              </div>
            ))}
          </div>
        )}
      </div>

      <div className="card">
        <h3 className="card-title">Import Local Protocol Profile JSON</h3>
        <textarea
          className="json-textarea"
          rows={6}
          value={importText}
          onChange={(e) => setImportText(e.target.value)}
          placeholder="Paste validated ProtocolProfile v1 JSON here..."
        />
        <div className="row-actions" style={{ marginTop: 10 }}>
          <button
            type="button"
            className="btn btn-primary"
            disabled={busy || !importText.trim()}
            onClick={() => {
              onImportProfile(importText);
              setImportText("");
            }}
          >
            Validate & Import Profile
          </button>
        </div>
      </div>
    </>
  );
}
