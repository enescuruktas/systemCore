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
              <h3 className="card-title">Eski AULA Verisi Algılandı</h3>
              <p className="card-desc">
                {migration.legacy_profile_count} profil ve{" "}
                {migration.legacy_backup_count} yedek bulundu:{" "}
                <code>%APPDATA%/SystemCore/aula</code>. Taşıma işlemi yok edici değildir ve
                orijinal dosyalara dokunmaz.
              </p>
            </div>
            <button
              type="button"
              className="btn btn-primary"
              disabled={busy}
              onClick={onApproveMigration}
            >
              Yok Edici Olmayan Kopyalamayı Onayla
            </button>
          </div>
        </div>
      )}

      <div className="card">
        <div className="card-header">
          <div>
            <h2 className="card-title">Yerel Cihaz Profilleri (%LOCALAPPDATA%/SystemCore)</h2>
            <p className="card-desc">
              İmzasız yerel profiller etiketleri, düzeni ve standart okumaları özelleştirebilir.
              Üretici yazma izinleri veremezler.
            </p>
          </div>
        </div>

        {profiles.length === 0 ? (
          <p className="card-desc">Henüz kayıtlı yerel profil yok. Oluşturmak için bir cihazı analiz edin.</p>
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
                  Sil
                </button>
              </div>
            ))}
          </div>
        )}
      </div>

      <div className="card">
        <h3 className="card-title">Yerel Protokol Profili JSON'unu İçe Aktar</h3>
        <textarea
          className="json-textarea"
          rows={6}
          value={importText}
          onChange={(e) => setImportText(e.target.value)}
          placeholder="Doğrulanmış ProtocolProfile v1 JSON'unu buraya yapıştırın..."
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
            Profili Doğrula ve İçe Aktar
          </button>
        </div>
      </div>
    </>
  );
}
