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
    const cleanName = newName.trim() || "Özel Yerel Profil";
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
            <h2 className="card-title">Yerel Masaüstü Profilleri (Atomik JSON)</h2>
            <p className="card-desc">
              %APPDATA%\SystemCore\aula\profiles\ altında saklanır. Her zaman CachedLocal olarak etiketlenir ve
              asla doğrulanmış donanım durumu gibi gösterilmez.
            </p>
          </div>
          <StateOriginBadge origin={snapshot.active_profile.state_origin} />
        </div>

        <div className="row-actions">
          <input
            aria-label="Profil Adı"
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
            Etkin Taslağa Yerel Olarak Kaydet
          </button>
          <button type="button" className="btn" onClick={handleExport} disabled={busy}>
            Etkin Profili JSON Olarak Dışa Aktar
          </button>
        </div>

        <div className="table-wrap" style={{ marginTop: 14 }}>
          <table className="table">
            <thead>
              <tr>
                <th>Ad</th>
                <th>ID</th>
                <th>Köken</th>
                <th>Güncelleme</th>
                <th>İşlemler</th>
              </tr>
            </thead>
            <tbody>
              {profiles.length === 0 ? (
                <tr>
                  <td colSpan={5} className="card-desc">
                    Henüz kayıtlı yerel profil yok.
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
                        Taslağa Yükle
                      </button>
                      <button
                        type="button"
                        className="btn btn-danger"
                        onClick={() => onDeleteProfile(p.id)}
                      >
                        Sil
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
              <h2 className="card-title">Doğrulanmış Donanım Yedeği ve Dahili Slotlar</h2>
              <p className="card-desc">
                Donanım yedekleri, klavye belleğinden doğrulanmış geri okuma gerektirir.
              </p>
            </div>
            {backupCap && <CapabilityBadge state={backupCap.state} />}
          </div>

          <div className="field" style={{ gap: 10 }}>
            <div className="stat-tile">
              <div className="row-actions">
                <strong>Dahili Donanım Profilleri</strong>
                {hwProfilesCap && <CapabilityBadge state={hwProfilesCap.state} />}
              </div>
              <span className="card-desc">{hwProfilesCap?.notes ?? ""}</span>
            </div>

            <div className="stat-tile">
              <span className="stat-label">Son Doğrulanmış Donanım Yedeği Kimliği</span>
              <span className="mono">{backupId ?? "Yok (henüz doğrulanmadı)"}</span>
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
                {dryRun ? "Deneme: Yedekleme Planı" : "Donanım Yedeğini Oku ve Kaydet"}
              </button>

              <label className="row-actions" style={{ fontSize: "0.82rem" }}>
                <input
                  type="checkbox"
                  checked={confirmRestore}
                  onChange={(e) => setConfirmRestore(e.target.checked)}
                />
                Geri yüklemeyi onayla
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
                Yedeği Geri Yükle
              </button>
            </div>
          </div>
        </div>

        <div className="card">
          <div className="card-header">
            <div>
              <h2 className="card-title">JSON İçe/Dışa Aktar</h2>
              <p className="card-desc">
                Şema doğrulamalı (schema_version=1, en fazla 1 MiB). İçe aktarılan yapılandırmalar her zaman
                CachedLocal olarak işaretlenir.
              </p>
            </div>
          </div>
          <div className="field">
            <textarea
              aria-label="Profil JSON"
              className="textarea"
              placeholder="İçe aktarmak için dışa aktarılan profil JSON'unu buraya yapıştırın..."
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
              JSON'u Doğrula ve İçe Aktar
            </button>
          </div>
        </div>
      </div>
    </>
  );
}
