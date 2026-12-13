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
          <h2 className="card-title">Sanitized Public Diagnostics</h2>
          <p className="card-desc">
            Generates an allowlisted JSON summary safe to share with AI coding agents or
            GitHub issues. Excludes MAC addresses, serial numbers, OS paths, container IDs,
            macro text, and keystrokes.
          </p>
        </div>
        <div className="row-actions">
          <button
            type="button"
            className="btn btn-primary"
            disabled={busy || !hasActiveSession}
            onClick={() => void handleGenerate()}
          >
            Generate Sanitized JSON
          </button>
          {diag && (
            <button type="button" className="btn" onClick={() => void handleCopy()}>
              {copied ? "Copied!" : "Copy JSON"}
            </button>
          )}
        </div>
      </div>

      {!hasActiveSession ? (
        <p className="card-desc">Select and analyze a device first to generate diagnostics.</p>
      ) : diag ? (
        <pre className="json-preview">{jsonText}</pre>
      ) : (
        <p className="card-desc">
          Click <strong>Generate Sanitized JSON</strong> to preview the exact output before
          copying.
        </p>
      )}
    </div>
  );
}
