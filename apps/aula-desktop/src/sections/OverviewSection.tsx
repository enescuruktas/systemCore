import { CapabilityBadge } from "../components/CapabilityBadge";
import { ProvenanceBadge, StateOriginBadge } from "../components/ProvenanceBadge";
import type { AulaCapabilityEntry, AulaCommand, AulaStateSnapshot } from "../types/aula";

interface Props {
  snapshot: AulaStateSnapshot;
  onRefresh: () => void;
  onRunCommand: (command: AulaCommand, confirmPersistent: boolean) => void;
  busy: boolean;
}

export function OverviewSection({ snapshot, onRefresh, onRunCommand, busy }: Props) {
  const { overview, capabilities, active_profile } = snapshot;

  const findCap = (id: AulaCapabilityEntry["id"]) =>
    capabilities.find((c) => c.id === id);

  return (
    <>
      {overview.official_software_warning && (
        <div className="banner banner-warn">
          <span>
            <strong>Conflict & Write Safety:</strong> {overview.official_software_warning}
          </span>
        </div>
      )}

      {overview.identity_status.kind === "unverified_candidate" ? (
        <div className="banner banner-warn">
          <span>
            <strong>Hardware Identity Not Verified:</strong> {overview.identity_status.reason}.{" "}
            Verification is read-only and retried automatically; use Refresh Discovery to retry
            now.
          </span>
        </div>
      ) : (
        <div className="banner banner-info">
          <span>
            <strong>Hardware Identity Verified:</strong>{" "}
            {overview.identity_status.variant === "f87_pro"
              ? "AULA F87 Pro"
              : overview.identity_status.variant}
            {snapshot.session?.identity_fingerprint
              ? ` (0x82 fingerprint [${snapshot.session.identity_fingerprint}], read ${snapshot.session.verified_at_utc ?? "this session"})`
              : ""}
          </span>
        </div>
      )}

      <div className="card">
        <div className="card-header">
          <div>
            <h2 className="card-title">Connected Keyboard Overview</h2>
            <p className="card-desc">
              Hardware state is read automatically once the keyboard identity is verified; the
              profile badge shows whether values come from the keyboard or a local cache.
            </p>
          </div>
          <div className="row-actions">
            <button
              type="button"
              className="btn btn-primary"
              disabled={overview.connection_mode !== "usb_wired" || busy}
              onClick={() => onRunCommand({ kind: "read_hardware_state" }, false)}
            >
              {busy ? "Working..." : "Re-read & Back Up Hardware State"}
            </button>
            <button type="button" className="btn" onClick={onRefresh} disabled={busy}>
              {busy ? "Refreshing..." : "Refresh Discovery"}
            </button>
          </div>
        </div>

        <div className="grid-3">
          <div className="stat-tile">
            <span className="stat-label">VID : PID / Product</span>
            <span className="stat-value">
              {overview.vid_pid ?? "Not connected"}
            </span>
            <span className="card-desc">
              {overview.product ?? "—"} ({overview.manufacturer ?? "—"})
            </span>
          </div>

          <div className="stat-tile">
            <span className="stat-label">Connection Mode & State</span>
            <span className="stat-value">{overview.connection_mode}</span>
            <span className="card-desc">State: {overview.connection_state}</span>
          </div>

          <div className="stat-tile">
            <span className="stat-label">USB Descriptor Nominal Rate</span>
            <div className="row-actions">
              <span className="stat-value">
                {overview.polling_rate_hz.value !== null
                  ? `${overview.polling_rate_hz.value} Hz`
                  : "Unavailable"}
              </span>
              <ProvenanceBadge provenance={overview.polling_rate_hz.provenance} />
            </div>
            <span className="card-desc">{overview.polling_rate_hz.note ?? ""}</span>
          </div>

          <div className="stat-tile">
            <span className="stat-label">Firmware Version</span>
            <div className="row-actions">
              <span className="stat-value">
                {overview.firmware_version.value ?? "Unavailable"}
              </span>
              <ProvenanceBadge provenance={overview.firmware_version.provenance} />
            </div>
            <span className="card-desc">{overview.firmware_version.note ?? ""}</span>
          </div>

          <div className="stat-tile">
            <span className="stat-label">Battery Level</span>
            <div className="row-actions">
              <span className="stat-value">
                {overview.battery_percent.value !== null
                  ? `${overview.battery_percent.value}%`
                  : "Unavailable"}
              </span>
              <ProvenanceBadge provenance={overview.battery_percent.provenance} />
            </div>
            <span className="card-desc">{overview.battery_percent.note ?? ""}</span>
          </div>

          <div className="stat-tile">
            <span className="stat-label">Active Desktop Profile</span>
            <div className="row-actions">
              <span className="stat-value">{active_profile.name}</span>
              <StateOriginBadge origin={active_profile.state_origin} />
            </div>
            <span className="card-desc">Updated: {active_profile.updated_at_utc}</span>
          </div>
        </div>
      </div>

      <div className="card">
        <div className="card-header">
          <div>
            <h2 className="card-title">Detected HID Channels ({overview.channels.length})</h2>
            <p className="card-desc">
              Windows splits MI_01 into separate Top-Level Collections. Multiple collections share
              0xFF00:0x0001 and are disambiguated by Feature length (6 B vs 520 B).
            </p>
          </div>
        </div>

        <div className="table-wrap">
          <table className="table">
            <thead>
              <tr>
                <th>Collection</th>
                <th>MI</th>
                <th>UsagePage : Usage</th>
                <th>In / Out / Feat (B)</th>
                <th>Feature Access</th>
              </tr>
            </thead>
            <tbody>
              {overview.channels.length === 0 ? (
                <tr>
                  <td colSpan={5} className="card-desc">
                    No AULA HID channels connected.
                  </td>
                </tr>
              ) : (
                overview.channels.map((ch) => (
                  <tr key={ch.device_path}>
                    <td className="mono">{ch.collection_tag}</td>
                    <td>{ch.interface_number ?? "—"}</td>
                    <td className="mono">
                      0x{ch.usage_page.toString(16).toUpperCase().padStart(4, "0")}:0x
                      {ch.usage.toString(16).toUpperCase().padStart(4, "0")}
                    </td>
                    <td className="mono">
                      {ch.input_bytes} / {ch.output_bytes} / {ch.feature_bytes}
                    </td>
                    <td>
                      <CapabilityBadge state={ch.access_state} />
                    </td>
                  </tr>
                ))
              )}
            </tbody>
          </table>
        </div>
      </div>

      <div className="card">
        <div className="card-header">
          <h2 className="card-title">Key Capability Summary</h2>
        </div>
        <div className="grid-2">
          {(
            [
              "device_discovery",
              "rgb_effects",
              "per_key_rgb",
              "side_lighting",
              "key_remapping",
              "macros",
              "debounce_config",
              "verified_hardware_backup",
            ] as const
          ).map((id) => {
            const cap = findCap(id);
            if (!cap) return null;
            return (
              <div key={id} className="stat-tile">
                <div className="row-actions">
                  <strong>{cap.name}</strong>
                  <CapabilityBadge state={cap.state} />
                </div>
                <span className="card-desc">{cap.notes}</span>
              </div>
            );
          })}
        </div>
      </div>
    </>
  );
}
