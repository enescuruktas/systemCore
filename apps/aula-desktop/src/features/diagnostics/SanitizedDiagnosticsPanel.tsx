import { useState } from "react";
import type { PublicSanitizedDiagnostic } from "../../types/systemcore";

interface Props {
  busy: boolean;
  hasActiveSession: boolean;
  onExportSanitized: () => Promise<PublicSanitizedDiagnostic | null>;
}

export function SanitizedDiagnosticsPanel({
  busy,
  hasActiveSession,
  onExportSanitized,
}: Props) {
  const [diag, setDiag] = useState<PublicSanitizedDiagnostic | null>(null);
  const [copied, setCopied] = useState(false);

  const handleGenerate = async () => {
    const res = await onExportSanitized();
    if (res) {
      setDiag(res);
      setCopied(false);
    }
  };

  const jsonText = diag ? JSON.stringify(diag, null, 2) : "";

  const handleCopy = async () => {
    if (!jsonText) return;
    await navigator.clipboard.writeText(jsonText);
    setCopied(true);
  };

  return (
    <div className="card">
      <div className="card-header">
        <div>
          <h2 className="card-title">Temizlenmiş Genel Tanılama</h2>
          <p className="card-desc">
            Yapay zekâ kodlama asistanları veya GitHub konularıyla paylaşılması güvenli, izin listesine
            dayalı bir JSON özeti oluşturur. MAC adreslerini, seri numaralarını, işletim sistemi yollarını,
            kapsayıcı kimliklerini, makro metnini ve tuş vuruşlarını içermez.
          </p>
        </div>
        <div className="row-actions">
          <button
            type="button"
            className="btn btn-primary"
            disabled={busy || !hasActiveSession}
            onClick={() => void handleGenerate()}
          >
            Temizlenmiş JSON Oluştur
          </button>
          {diag && (
            <button type="button" className="btn" onClick={() => void handleCopy()}>
              {copied ? "Kopyalandı!" : "JSON'u Kopyala"}
            </button>
          )}
        </div>
      </div>

      {!hasActiveSession ? (
        <p className="card-desc">Tanılama oluşturmak için önce bir cihaz seçip analiz edin.</p>
      ) : diag ? (
        <pre className="json-preview">{jsonText}</pre>
      ) : (
        <p className="card-desc">
          <strong>Temizlenmiş JSON Oluştur</strong> düğmesine tıklayarak çıktının tam halini kopyalamadan önce
          önizleyin.
        </p>
      )}
    </div>
  );
}
