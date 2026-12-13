import { useState } from "react";
import { CapabilityBadge } from "../components/CapabilityBadge";
import { ProvenanceBadge } from "../components/ProvenanceBadge";
import type {
  AulaCapabilityId,
  AulaCommand,
  AulaProfile,
  AulaStateSnapshot,
  PowerConfig,
} from "../types/aula";

interface Props {
  snapshot: AulaStateSnapshot;
  dryRun: boolean;
  onUpdateDraft: (updater: (p: AulaProfile) => AulaProfile) => void;
  onRunCommand: (command: AulaCommand, confirmPersistent: boolean) => void;
  busy: boolean;
}

export function PowerSection({
  snapshot,
  dryRun,
  onUpdateDraft,
  onRunCommand,
  busy,
}: Props) {
  const [confirmFlash, setConfirmFlash] = useState(false);

  const cap = (id: AulaCapabilityId) =>
    snapshot.capabilities.find((c) => c.id === id);

  const batteryCap = cap("battery_read");
  const pollingReadCap = cap("polling_rate_read");
  const pollingWriteCap = cap("polling_rate_write");
  const debounceCap = cap("debounce_config");
  const sleepCap = cap("sleep_timer");


  const power = snapshot.active_profile.power;
  const canWriteSession = !snapshot.read_only_mode || dryRun;
  const canWriteDebounce =
    debounceCap?.state.status === "supported" && canWriteSession;
  const canWriteSleep =
    sleepCap?.state.status === "supported" && canWriteSession;


  const updatePower = (patch: Partial<PowerConfig>) => {
    onUpdateDraft((prev) => ({
      ...prev,
      state_origin: "cached_local",
      power: { ...prev.power, ...patch },
    }));
  };

  return (
    <>
      <div className="grid-2">
        <div className="card">
          <div className="card-header">
            <div>
              <h2 className="card-title">Battery & Charging Telemetry</h2>
              <p className="card-desc">
                Strictly evidence-based: never fabricated or estimated in wired mode.
              </p>
            </div>
            {batteryCap && <CapabilityBadge state={batteryCap.state} />}
          </div>

          <div className="grid-2">
            <div className="stat-tile">
              <span className="stat-label">Battery Percentage</span>
              <div className="row-actions">
                <span className="stat-value">
                  {snapshot.overview.battery_percent.value !== null
                    ? `${snapshot.overview.battery_percent.value}%`
                    : "Unavailable"}
                </span>
                <ProvenanceBadge
                  provenance={snapshot.overview.battery_percent.provenance}
                />
              </div>
              <span className="card-desc">
                {snapshot.overview.battery_percent.note ?? ""}
              </span>
            </div>

            <div className="stat-tile">
              <span className="stat-label">Charging Status</span>
              <div className="row-actions">
                <span className="stat-value">
                  {snapshot.overview.battery_charging.value !== null
                    ? snapshot.overview.battery_charging.value
                      ? "Charging"
                      : "Discharging"
                    : "Unavailable"}
                </span>
                <ProvenanceBadge
                  provenance={snapshot.overview.battery_charging.provenance}
                />
              </div>
              <span className="card-desc">
                {snapshot.overview.battery_charging.note ?? ""}
              </span>
            </div>
          </div>
        </div>

        <div className="card">
          <div className="card-header">
            <div>
              <h2 className="card-title">USB Descriptor Polling Interval</h2>
              <p className="card-desc">
                Derived from USB endpoint descriptor bInterval (not independently measured effective
                scan/report rate).
              </p>
            </div>
            {pollingReadCap && <CapabilityBadge state={pollingReadCap.state} />}
          </div>

          <div className="stat-tile" style={{ marginBottom: 12 }}>
            <span className="stat-label">Nominal USB Descriptor Rate (bInterval)</span>
            <div className="row-actions">
              <span className="stat-value">
                {snapshot.overview.polling_rate_hz.value !== null
                  ? `${snapshot.overview.polling_rate_hz.value} Hz`
                  : "Unavailable"}
              </span>
              <ProvenanceBadge
                provenance={snapshot.overview.polling_rate_hz.provenance}
              />
            </div>
            <span className="card-desc">
              {snapshot.overview.polling_rate_hz.note ?? ""}
            </span>
          </div>

          <div className="stat-tile">
            <div className="row-actions">
              <strong>Polling Rate Write Control</strong>
              {pollingWriteCap && <CapabilityBadge state={pollingWriteCap.state} />}
            </div>
            <span className="card-desc">{pollingWriteCap?.notes ?? ""}</span>
          </div>
        </div>
      </div>

      <div className="card">
        <div className="card-header">
          <div>
            <h2 className="card-title">Debounce, Sleep Timer & Power Management</h2>
            <p className="card-desc">
              Debounce stage (1–5) and sleep timer (0–20 min presets) are read from the keyboard and written with backup + readback. The F87 Pro has no separate LED idle timer register.
            </p>
          </div>
          <div className="row-actions">
            {debounceCap && <CapabilityBadge state={debounceCap.state} />}
            {sleepCap && <CapabilityBadge state={sleepCap.state} />}
          </div>
        </div>

        <div className="form-grid">
          <div className="field">
            <label htmlFor="pwr-debounce">
              Switch Debounce Stage ({power.debounce_ms}/5)
            </label>
            <input
              id="pwr-debounce"
              type="range"
              min={1}
              max={5}
              value={power.debounce_ms}
              onChange={(e) => updatePower({ debounce_ms: Number(e.target.value) })}
            />
          </div>

          <div className="field">
            <label htmlFor="pwr-sleep">Sleep Timer</label>
            <select
              id="pwr-sleep"
              className="select"
              value={power.sleep_timer_minutes}
              onChange={(e) =>
                updatePower({ sleep_timer_minutes: Number(e.target.value) })
              }
            >
              {[0, 1, 2, 3, 4, 5, 10, 15, 20].map((min) => (
                <option key={min} value={min}>
                  {min === 0 ? "Disabled (0 min)" : `${min} min`}
                </option>
              ))}
            </select>
          </div>


        </div>

        <div className="row-actions" style={{ marginTop: 16 }}>
          <label className="row-actions" style={{ fontSize: "0.82rem" }}>
            <input
              type="checkbox"
              checked={confirmFlash}
              onChange={(e) => setConfirmFlash(e.target.checked)}
            />
            Confirm persistent register write
          </label>
          <button
            type="button"
            className="btn"
            disabled={!canWriteDebounce || (!confirmFlash && !dryRun) || busy}
            onClick={() =>
              onRunCommand(
                { kind: "set_debounce", payload: power.debounce_ms },
                confirmFlash
              )
            }
          >
            {dryRun ? "Dry-Run Debounce" : "Apply Debounce"}
          </button>
          <button
            type="button"
            className="btn"
            disabled={!canWriteSleep || (!confirmFlash && !dryRun) || busy}
            onClick={() =>
              onRunCommand(
                { kind: "set_sleep_timer", payload: power.sleep_timer_minutes },
                confirmFlash
              )
            }
          >
            {dryRun ? "Dry-Run Sleep Timer" : "Apply Sleep Timer"}
          </button>

        </div>
      </div>
    </>
  );
}
