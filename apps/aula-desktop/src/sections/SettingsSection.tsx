import type { AulaStateSnapshot } from "../types/aula";

interface Props {
  snapshot: AulaStateSnapshot;
  dryRun: boolean;
  onToggleDryRun: (next: boolean) => void;
  onToggleReadOnly: (readOnly: boolean) => void;
  busy: boolean;
}

export function SettingsSection({
  snapshot,
  dryRun,
  onToggleDryRun,
  onToggleReadOnly,
  busy,
}: Props) {
  return (
    <>
      <div className="card">
        <div className="card-header">
          <div>
            <h2 className="card-title">Session Safety & Write Boundaries</h2>
            <p className="card-desc">
              SystemCore reads and verifies the keyboard automatically and opens every session
              read-only. Writes need an explicit unlock (also available in the top bar), per-action
              confirmation, backup and readback; unverified or unsupported opcodes stay blocked at
              the Rust layer.
            </p>
          </div>
        </div>

        <div className="grid-2">
          <div className="stat-tile">
            <strong>Read-Only Session Lock</strong>
            <span className="card-desc">
              Current state:{" "}
              <strong>{snapshot.read_only_mode ? "Locked (Read-Only)" : "Unlocked"}</strong>
            </span>
            <div className="row-actions" style={{ marginTop: 8 }}>
              <button
                type="button"
                className={`btn ${snapshot.read_only_mode ? "btn-primary" : ""}`}
                disabled={busy}
                onClick={() => onToggleReadOnly(!snapshot.read_only_mode)}
              >
                {snapshot.read_only_mode
                  ? "Unlock Session for Verified Writes"
                  : "Re-Lock Read-Only Mode"}
              </button>
            </div>
          </div>

          <div className="stat-tile">
            <strong>Dry-Run Frame Inspector</strong>
            <span className="card-desc">
              Validates command ranges, checksums, and 520-byte Feature plans in Rust without
              touching hardware.
            </span>
            <label className="row-actions" style={{ marginTop: 8, fontSize: "0.85rem" }}>
              <input
                type="checkbox"
                checked={dryRun}
                onChange={(e) => onToggleDryRun(e.target.checked)}
              />
              Enable Dry-Run Mode
            </label>
          </div>
        </div>
      </div>

      <div className="card">
        <div className="card-header">
          <h2 className="card-title">Hardware Safety Policy</h2>
        </div>
        <ul className="card-desc" style={{ lineHeight: 1.7, paddingLeft: 20 }}>
          <li>
            <strong>Firmware Safety:</strong> Bootloader, DFU, ISP, and firmware flashing commands
            are permanently blocked by the Rust protocol allowlist.
          </li>
          <li>
            <strong>Shared VID:PID Guard:</strong> `258A:010C` is shared across several AULA
            boards. Capabilities are enabled only after the keyboard's own 0x82 fingerprint is read
            in the current session, and every write re-checks it.
          </li>
          <li>
            <strong>Manufacturer Conflict Avoidance:</strong> Always exit the official AULA driver
            before performing live HID writes to prevent concurrent `HidD_SetFeature` races on
            `MI_01&COL05` / `COL06`.
          </li>
        </ul>
      </div>
    </>
  );
}
