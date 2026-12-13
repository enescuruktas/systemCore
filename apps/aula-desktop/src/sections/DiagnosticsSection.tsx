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
            <h2 className="card-title">Current Hardware Session</h2>
            <p className="card-desc mono">
              {snapshot.session
                ? `Session #${snapshot.session.session_id} started ${snapshot.session.started_at_utc}; identity ${
                    snapshot.session.verified_at_utc
                      ? `verified ${snapshot.session.verified_at_utc} [${snapshot.session.identity_fingerprint ?? ""}]`
                      : "not verified"
                  }; state revision ${snapshot.revision}`
                : `No active hardware session; state revision ${snapshot.revision}`}
            </p>
          </div>
        </div>
      </div>

      <div className="card">
        <div className="card-header">
          <div>
            <h2 className="card-title">Evidence-Based Capability Matrix</h2>
            <p className="card-desc">
              Every feature distinguishes Supported, Unsupported, AccessDenied, and Unverified
              states with explicit safety tiers.
            </p>
          </div>
          <button
            type="button"
            className="btn btn-primary"
            onClick={handleExport}
            disabled={busy}
          >
            Generate Diagnostics JSON
          </button>
        </div>

        <div className="table-wrap">
          <table className="table">
            <thead>
              <tr>
                <th>Capability</th>
                <th>Category</th>
                <th>Status</th>
                <th>Write Class</th>
                <th>Evidence Tier</th>
                <th>Notes</th>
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
            <h2 className="card-title">Redacted Diagnostics Export</h2>
          </div>
          <textarea
            aria-label="Diagnostics JSON"
            className="textarea"
            readOnly
            value={diagJson}
          />
        </div>
      )}

      <div className="card">
        <div className="card-header">
          <h2 className="card-title">Command & Validation Audit Log</h2>
        </div>
        <div className="table-wrap">
          <table className="table">
            <thead>
              <tr>
                <th>UTC Timestamp</th>
                <th>Command</th>
                <th>Dry-Run</th>
                <th>Outcome</th>
                <th>Detail</th>
              </tr>
            </thead>
            <tbody>
              {snapshot.audit_log.length === 0 ? (
                <tr>
                  <td colSpan={5} className="card-desc">
                    No hardware events recorded yet.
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
                    <td>{entry.dry_run ? "Yes" : "No"}</td>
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
