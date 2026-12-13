import { useEffect, useState } from "react";
import { CapabilityBadge } from "../components/CapabilityBadge";
import type { AulaStateSnapshot } from "../types/aula";

interface Props {
  snapshot: AulaStateSnapshot;
  onExportDiagnostics: () => Promise<string>;
  busy: boolean;
}

export function DiagnosticsSection({
  snapshot,
  onExportDiagnostics,
  busy,
}: Props) {
  const [diagJson, setDiagJson] = useState("");

  // A previously generated export describes an older session once the session or identity changes.
  useEffect(() => {
    setDiagJson("");
  }, [snapshot.session?.session_id, snapshot.session?.verified_at_utc]);

  const handleExport = async () => {
    const out = await onExportDiagnostics();
    setDiagJson(out);
  };

  return (
    <>
      <div className="card">
        <div className="card-header">
          <div>
            <h2 className="card-title">Geçerli Donanım Oturumu</h2>
            <p className="card-desc mono">
              {snapshot.session
                ? `Oturum #${snapshot.session.session_id} başlangıç ${snapshot.session.started_at_utc}; kimlik ${
                    snapshot.session.verified_at_utc
                      ? `doğrulandı ${snapshot.session.verified_at_utc} [${snapshot.session.identity_fingerprint ?? ""}]`
                      : "doğrulanmadı"
                  }; durum revizyonu ${snapshot.revision}`
                : `Etkin donanım oturumu yok; durum revizyonu ${snapshot.revision}`}
            </p>
          </div>
        </div>
      </div>

      <div className="card">
        <div className="card-header">
          <div>
            <h2 className="card-title">Kanıta Dayalı Yetenek Matrisi</h2>
            <p className="card-desc">
              Her özellik; Destekleniyor, Desteklenmiyor, Erişim Reddedildi ve Doğrulanmadı durumlarını açık güvenlik kademeleriyle ayırır.
            </p>
          </div>
          <button
            type="button"
            className="btn btn-primary"
            onClick={handleExport}
            disabled={busy}
          >
            Tanılama JSON'u Oluştur
          </button>
        </div>

        <div className="table-wrap">
          <table className="table">
            <thead>
              <tr>
                <th>Yetenek</th>
                <th>Kategori</th>
                <th>Durum</th>
                <th>Yazma Sınıfı</th>
                <th>Kanıt Kademesi</th>
                <th>Notlar</th>
              </tr>
            </thead>
            <tbody>
              {snapshot.capabilities.map((c) => (
                <tr key={c.id}>
                  <td>{c.name}</td>
                  <td>{c.category}</td>
                  <td>
                    <CapabilityBadge state={c.state} />
                  </td>
                  <td className="mono">{c.access_mode}</td>
                  <td className="mono">{c.evidence_tier}</td>
                  <td className="card-desc">{c.notes}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </div>

      {diagJson && (
        <div className="card">
          <div className="card-header">
            <h2 className="card-title">Maskelenmiş Tanılama Dışa Aktarımı</h2>
          </div>
          <textarea
            aria-label="Tanılama JSON"
            className="textarea"
            readOnly
            value={diagJson}
          />
        </div>
      )}

      <div className="card">
        <div className="card-header">
          <h2 className="card-title">Komut ve Doğrulama Denetim Günlüğü</h2>
        </div>
        <div className="table-wrap">
          <table className="table">
            <thead>
              <tr>
                <th>UTC Zaman Damgası</th>
                <th>Komut</th>
                <th>Dry-Run</th>
                <th>Sonuç</th>
                <th>Ayrıntı</th>
              </tr>
            </thead>
            <tbody>
              {snapshot.audit_log.length === 0 ? (
                <tr>
                  <td colSpan={5} className="card-desc">
                    Henüz donanım olayı kaydedilmedi.
                  </td>
                </tr>
              ) : (
                snapshot.audit_log
                  .filter(
                    (entry) =>
                      !snapshot.session ||
                      entry.timestamp_utc >= snapshot.session.started_at_utc
                  )
                  .map((entry, idx) => (
                  <tr key={`${entry.timestamp_utc}-${idx}`}>
                    <td className="mono">{entry.timestamp_utc}</td>
                    <td className="mono">{entry.command_name}</td>
                    <td>{entry.dry_run ? "Evet" : "Hayır"}</td>
                    <td>{entry.outcome}</td>
                    <td className="card-desc">{entry.detail}</td>
                  </tr>
                ))
              )}
            </tbody>
          </table>
        </div>
      </div>
    </>
  );
}
