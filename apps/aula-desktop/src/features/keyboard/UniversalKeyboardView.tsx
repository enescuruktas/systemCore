import { CapabilityBadge } from "../../components/CapabilityBadge";
import { ProvenanceBadge } from "../../components/ProvenanceBadge";
import type { ActiveDeviceSession, AppSnapshot } from "../../types/systemcore";
import { verificationLabel } from "../../utils/capabilityGate";

interface Props {
  snapshot: AppSnapshot;
  session: ActiveDeviceSession;
  busy: boolean;
  onSwitchDevice: () => void;
  onAnalyzeUncached: () => void;
  onReconnect: () => void;
  onForgetActive: (bindingId: string) => void;
}

export function UniversalKeyboardView({
  snapshot,
  session,
  busy,
  onSwitchDevice,
  onAnalyzeUncached,
  onReconnect,
  onForgetActive,
}: Props) {
  const activeSummary = snapshot.discovered_devices.find(
    (d) => d.runtime_id === session.runtime_id
  );
  const bt = session.bluetooth_snapshot;
  const battery = bt?.battery_percent ?? activeSummary?.battery_percent;
  const insp = session.last_inspection;

  const hardwareMfg =
    bt?.device_info?.manufacturer ?? session.analysis.fingerprint.manufacturer ?? null;
  const driverProv = activeSummary?.driver_provider ?? null;

  return (
    <>
      {insp && (
        <div
          className={`banner ${
            insp.status === "error" || insp.status === "inaccessible"
              ? "banner-warn"
              : "banner-info"
          }`}
        >
          <div>
            <strong>
              Inspection Result ({insp.mode} · {insp.status}):
            </strong>{" "}
            {insp.message}
            <div className="card-desc" style={{ marginTop: 4 }}>
              WinRT BT ID: {insp.winrt_resolved ? "Resolved" : "Missing"} · Vendor GATT
              Services: {insp.vendor_gatt_services_found} · Vendor HID Collections:{" "}
              {insp.vendor_hid_collections_found} · {insp.performed_at_utc}
            </div>
          </div>
        </div>
      )}

      <div className="card">
        <div className="card-header">
          <div>
            <h2 className="card-title">
              {activeSummary?.display_label ?? "Selected Device"}
            </h2>
            <p className="card-desc">
              Transport: <strong>{session.transport}</strong> · Connection:{" "}
              <strong>{session.connection_state}</strong> · Match:{" "}
              <strong>{session.analysis.match_result.level}</strong>
              {activeSummary?.vid_pid ? ` · VID:PID ${activeSummary.vid_pid}` : ""}
            </p>
          </div>
          <div className="row-actions">
            <button type="button" className="btn" onClick={onSwitchDevice}>
              Switch Device
            </button>
            <button
              type="button"
              className="btn btn-primary"
              disabled={busy}
              onClick={onAnalyzeUncached}
            >
              {busy ? "Inspecting..." : "Deep Standard Inspect"}
            </button>
            <button type="button" className="btn" disabled={busy} onClick={onReconnect}>
              Reconnect
            </button>
            {activeSummary?.remembered_binding_id && (
              <button
                type="button"
                className="btn"
                disabled={busy}
                onClick={() => onForgetActive(activeSummary.remembered_binding_id!)}
              >
                Forget
              </button>
            )}
          </div>
        </div>

        <div className="grid-3">
          <div className="stat-tile">
            <span className="stat-label">Standard Battery</span>
            <div className="row-actions">
              <span className="stat-value">
                {battery && battery.value !== null ? `${battery.value}%` : "Unavailable"}
              </span>
              {battery && <ProvenanceBadge provenance={battery.provenance} />}
            </div>
            <span className="card-desc">
              {battery?.note ?? "Charging state is never inferred from percentage."}
            </span>
          </div>

          <div className="stat-tile">
            <span className="stat-label">Protocol Match</span>
            <span className="stat-value">
              {session.analysis.match_result.selected_profile_id ?? "No Vendor Match"}
            </span>
            <span className="card-desc">{session.analysis.match_result.summary}</span>
          </div>

          <div className="stat-tile">
            <span className="stat-label">Hardware & Driver Provenance</span>
            <span className="stat-value">
              {bt?.device_info?.model_number ??
                session.analysis.fingerprint.model ??
                activeSummary?.display_label ??
                "Not exposed"}
            </span>
            <span className="card-desc">
              Hardware Mfg: {hardwareMfg ?? "Unreported"} · OS Driver:{" "}
              {driverProv ?? "—"} · FW:{" "}
              {bt?.device_info?.firmware_revision ??
                session.analysis.fingerprint.firmware_revision ??
                "—"}
            </span>
          </div>
        </div>
      </div>

      <div className="card">
        <h3 className="card-title">Capability & Verification Matrix</h3>
        <p className="card-desc">
          Only verified capabilities for this exact transport and target are unlocked.
        </p>
        <div className="cap-list">
          {session.capabilities.map((cap) => (
            <div key={cap.capability} className="cap-row">
              <div>
                <strong>{cap.capability}</strong>
                <span className="chip chip-inline">{verificationLabel(cap.verification)}</span>
              </div>
              <CapabilityBadge state={cap.state} />
            </div>
          ))}
        </div>
      </div>

      {bt && bt.gatt_services.length > 0 && (
        <div className="card">
          <h3 className="card-title">Accessible GATT Services & Characteristics (Read-Only)</h3>
          <div className="cap-list">
            {bt.gatt_services.map((svc) => (
              <div key={svc.uuid} className="cap-row" style={{ alignItems: "flex-start" }}>
                <div style={{ flex: 1 }}>
                  <strong>{svc.standard_name ?? "Vendor / Custom Service"}</strong>{" "}
                  <span className="chip">
                    {svc.is_standard ? "Standard" : "Non-Standard / Vendor"}
                  </span>
                  <div className="card-desc">
                    <code>{svc.uuid}</code> · {svc.characteristics.length} characteristic(s)
                  </div>
                  {svc.characteristics.length > 0 && (
                    <ul className="notes-list">
                      {svc.characteristics.map((ch) => {
                        const flags = [
                          ch.properties.read ? "Read" : null,
                          ch.properties.write ? "Write" : null,
                          ch.properties.write_without_response ? "WriteNoResp" : null,
                          ch.properties.notify ? "Notify" : null,
                          ch.properties.indicate ? "Indicate" : null,
                        ]
                          .filter(Boolean)
                          .join(", ");
                        return (
                          <li key={ch.uuid}>
                            <code>{ch.uuid}</code> [{flags || "None"}] — {ch.access_outcome}
                          </li>
                        );
                      })}
                    </ul>
                  )}
                </div>
                <span className="chip">{svc.access_outcome}</span>
              </div>
            ))}
          </div>
        </div>
      )}

      {activeSummary && activeSummary.endpoints.length > 0 && (
        <div className="card">
          <h3 className="card-title">Discovered Endpoints & HID Metadata</h3>
          <div className="cap-list">
            {activeSummary.endpoints.map((ep, idx) => (
              <div key={idx} className="cap-row">
                <div>
                  <strong>{ep.interface_kind.toUpperCase()}</strong>
                  <div className="card-desc">{ep.detail}</div>
                </div>
                <span className="chip">{ep.access_state}</span>
              </div>
            ))}
          </div>
        </div>
      )}

      {(session.analysis.explanations.length > 0 ||
        session.analysis.missing_evidence.length > 0 ||
        (bt && bt.notes.length > 0)) && (
        <div className="card">
          <h3 className="card-title">Protocol Evidence, Missing Information & Notes</h3>
          <ul className="notes-list">
            {session.analysis.explanations.map((line, i) => (
              <li key={`exp-${i}`}>{line}</li>
            ))}
            {bt?.notes.map((line, i) => (
              <li key={`bt-${i}`}>{line}</li>
            ))}
            {session.analysis.missing_evidence.map((line, i) => (
              <li key={`miss-${i}`}>Missing: {line}</li>
            ))}
          </ul>
        </div>
      )}
    </>
  );
}
