import { useState } from "react";
import { CapabilityBadge } from "../components/CapabilityBadge";
import { KeyboardCanvas } from "../components/KeyboardCanvas";
import type {
  AulaCapabilityId,
  AulaCommand,
  AulaProfile,
  AulaStateSnapshot,
  KeyPosition,
  LightingConfig,
  LightingEffect,
  RgbColor,
  SideLightConfig,
  SideLightMode,
} from "../types/aula";

interface Props {
  snapshot: AulaStateSnapshot;
  layout: KeyPosition[];
  dryRun: boolean;
  onUpdateDraft: (updater: (p: AulaProfile) => AulaProfile) => void;
  onRunCommand: (command: AulaCommand, confirmPersistent: boolean) => void;
  busy: boolean;
}

const EFFECTS: Array<{ value: LightingEffect; label: string }> = [
  { value: "off", label: "Off (LEDs Disabled)" },
  { value: "static", label: "Static (Always On)" },
  { value: "breathing", label: "Breathing" },
  { value: "rainbow_wave", label: "Rainbow" },
  { value: "reactive_single", label: "Flash Away" },
  { value: "raindrop", label: "Raindrops" },
  { value: "reactive_ripple", label: "Ripples" },
  { value: "starlight", label: "Twinkling Stars" },
  { value: "snake", label: "Retro Snake" },
  { value: "neon_stream", label: "Neon Stream" },
  { value: "aurora", label: "Reactive (Shadow)" },
  { value: "sine_wave", label: "Sine Wave" },
  { value: "vortex", label: "Windmill" },
  { value: "spectrum_cycle", label: "Color Waterfall" },
  { value: "fireworks", label: "Blossoming" },
];

const SIDE_MODES: SideLightMode[] = ["off", "static", "breathing", "flow", "neon"];

function hexToRgb(hex: string): RgbColor {
  const clean = hex.replace("#", "");
  if (clean.length !== 6) return { r: 0, g: 200, b: 255 };
  return {
    r: Number.parseInt(clean.slice(0, 2), 16) || 0,
    g: Number.parseInt(clean.slice(2, 4), 16) || 0,
    b: Number.parseInt(clean.slice(4, 6), 16) || 0,
  };
}

function rgbToHex(c: RgbColor): string {
  const h = (n: number) => Math.max(0, Math.min(255, n)).toString(16).padStart(2, "0");
  return `#${h(c.r)}${h(c.g)}${h(c.b)}`;
}

export function LightingSection({
  snapshot,
  layout,
  dryRun,
  onUpdateDraft,
  onRunCommand,
  busy,
}: Props) {
  const [selectedKey, setSelectedKey] = useState<KeyPosition | null>(layout[0] ?? null);
  const [confirmFlash, setConfirmFlash] = useState(false);
  const [confirmPerKeyFlash, setConfirmPerKeyFlash] = useState(false);
  const [confirmSideFlash, setConfirmSideFlash] = useState(false);

  const capState = (id: AulaCapabilityId) =>
    snapshot.capabilities.find((c) => c.id === id);

  const rgbCap = capState("rgb_effects");
  const paramsCap = capState("lighting_parameters");
  const perKeyCap = capState("per_key_rgb");
  const sideCap = capState("side_lighting");
  const musicCap = capState("music_reactive_lighting");
  const telemCap = capState("telemetry_reactive_lighting");

  const canWrite = !snapshot.read_only_mode || dryRun;
  const rgbAllowed = rgbCap?.state.status === "supported" && canWrite;
  const perKeyAllowed = perKeyCap?.state.status === "supported" && canWrite;
  const sideAllowed = sideCap?.state.status === "supported" && canWrite;
  const musicAllowed = musicCap?.state.status === "supported" && canWrite;
  const telemAllowed = telemCap?.state.status === "supported" && canWrite;
  const reactiveMode = snapshot.reactive_mode;

  const lighting = snapshot.active_profile.lighting;
  const side = snapshot.active_profile.side_light;

  const updateLighting = (patch: Partial<LightingConfig>) => {
    onUpdateDraft((prev) => ({
      ...prev,
      state_origin: "cached_local",
      lighting: { ...prev.lighting, ...patch },
    }));
  };

  const updateSide = (patch: Partial<SideLightConfig>) => {
    onUpdateDraft((prev) => ({
      ...prev,
      state_origin: "cached_local",
      side_light: { ...prev.side_light, ...patch },
    }));
  };

  const setKeyColor = (keyId: string, color: RgbColor) => {
    onUpdateDraft((prev) => {
      const rest = prev.per_key.filter((e) => e.key_id !== keyId);
      return {
        ...prev,
        state_origin: "cached_local",
        per_key: [...rest, { key_id: keyId, color }],
      };
    });
  };

  const selectedKeyColor = selectedKey
    ? snapshot.active_profile.per_key.find((e) => e.key_id === selectedKey.id)?.color ??
      lighting.primary_color
    : lighting.primary_color;

  return (
    <>
      <div className="card">
        <div className="card-header">
          <div>
            <h2 className="card-title">Global RGB Lighting</h2>
            <p className="card-desc">
              F87 Pro wired 0x04/0x0A updates onboard keyboard memory directly with automatic
              pre-write backup and readback verification.
            </p>
          </div>
          <div className="row-actions">
            {rgbCap && <CapabilityBadge state={rgbCap.state} />}
            {paramsCap && <CapabilityBadge state={paramsCap.state} />}
          </div>
        </div>

        {rgbCap && rgbCap.state.status !== "supported" && (
          <div className="banner banner-warn" style={{ marginBottom: 14 }}>
            <span>
              <strong>
                {rgbCap.state.status === "unsupported"
                  ? "Not Supported:"
                  : rgbCap.state.status === "access_denied"
                    ? "Access Denied:"
                    : "Waiting For Identity Verification:"}
              </strong>{" "}
              {rgbCap.state.reason} Local profile drafts remain editable; hardware controls stay
              disabled.
            </span>
          </div>
        )}
        {rgbCap && rgbCap.state.status === "supported" && snapshot.read_only_mode && !dryRun && (
          <div className="banner banner-info" style={{ marginBottom: 14 }}>
            <span>
              Hardware writes are locked for this session. Use <strong>Unlock Writes</strong> in
              the top bar to enable them; persistent writes still need per-action confirmation.
            </span>
          </div>
        )}

        <div className="form-grid">
          <div className="field">
            <label htmlFor="rgb-effect">Hardware Effect</label>
            <select
              id="rgb-effect"
              className="select"
              value={lighting.effect}
              onChange={(e) =>
                updateLighting({ effect: e.target.value as LightingEffect })
              }
            >
              {EFFECTS.map((eff) => (
                <option key={eff.value} value={eff.value}>
                  {eff.label}
                </option>
              ))}
            </select>
          </div>


          <div className="field">
            <label htmlFor="rgb-brightness">Brightness ({lighting.brightness}/4)</label>
            <input
              id="rgb-brightness"
              type="range"
              min={0}
              max={4}
              value={lighting.brightness}
              onChange={(e) =>
                updateLighting({ brightness: Number(e.target.value) })
              }
            />
          </div>

          <div className="field">
            <label htmlFor="rgb-speed">Speed ({lighting.speed}/4)</label>
            <input
              id="rgb-speed"
              type="range"
              min={0}
              max={4}
              value={lighting.speed}
              onChange={(e) => updateLighting({ speed: Number(e.target.value) })}
            />
          </div>

          <div className="field">
            <label htmlFor="rgb-color">Primary Color</label>
            <input
              id="rgb-color"
              type="color"
              className="input"
              value={rgbToHex(lighting.primary_color)}
              onChange={(e) =>
                updateLighting({ primary_color: hexToRgb(e.target.value) })
              }
            />
          </div>

          <div className="field">
            <label htmlFor="rgb-rainbow">Palette Mode</label>
            <select
              id="rgb-rainbow"
              className="select"
              value={lighting.rainbow_mode ? "rainbow" : "custom"}
              onChange={(e) =>
                updateLighting({ rainbow_mode: e.target.value === "rainbow" })
              }
            >
              <option value="rainbow">Rainbow Cycle</option>
              <option value="custom">Custom Single Color</option>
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
            Confirm onboard keyboard write (auto-backup + readback)
          </label>

          <button
            type="button"
            className="btn btn-primary"
            disabled={!rgbAllowed || (!confirmFlash && !dryRun) || busy}
            onClick={() =>
              onRunCommand(
                { kind: "commit_lighting", payload: lighting },
                confirmFlash
              )
            }
          >
            {dryRun ? "Dry-Run Lighting Write" : "Apply & Commit to Keyboard"}
          </button>
        </div>
      </div>

      <div className="card">
        <div className="card-header">
          <div>
            <h2 className="card-title">Per-Key RGB Matrix Editor</h2>
            <p className="card-desc">
              Select a key on the 87-key layout to assign custom per-key draft colors.
            </p>
          </div>
          {perKeyCap && <CapabilityBadge state={perKeyCap.state} />}
        </div>

        <KeyboardCanvas
          keys={layout}
          selectedKeyId={selectedKey?.id ?? null}
          onSelectKey={setSelectedKey}
          perKeyColors={snapshot.active_profile.per_key}
        />

        <div className="row-actions" style={{ marginTop: 14 }}>
          <span className="card-desc">
            Selected key:{" "}
            <strong>{selectedKey ? `${selectedKey.label} (${selectedKey.id})` : "None"}</strong>
          </span>
          {selectedKey && (
            <input
              aria-label="Selected key color"
              type="color"
              className="input"
              value={rgbToHex(selectedKeyColor)}
              onChange={(e) => setKeyColor(selectedKey.id, hexToRgb(e.target.value))}
            />
          )}
          <button
            type="button"
            className="btn"
            disabled={!perKeyAllowed || busy}
            onClick={() =>
              onRunCommand(
                {
                  kind: "preview_per_key",
                  payload: snapshot.active_profile.per_key,
                },
                false
              )
            }
          >
            {dryRun ? "Dry-Run Per-Key" : "Preview Per-Key"}
          </button>
          <label className="row-actions" style={{ fontSize: "0.82rem" }}>
            <input
              type="checkbox"
              checked={confirmPerKeyFlash}
              onChange={(e) => setConfirmPerKeyFlash(e.target.checked)}
            />
            Confirm persistent per-key write
          </label>
          <button
            type="button"
            className="btn btn-primary"
            disabled={!perKeyAllowed || (!confirmPerKeyFlash && !dryRun) || busy}
            onClick={() =>
              onRunCommand(
                {
                  kind: "commit_per_key",
                  payload: snapshot.active_profile.per_key,
                },
                confirmPerKeyFlash
              )
            }
          >
            {dryRun ? "Dry-Run Per-Key Commit" : "Commit Per-Key to Keyboard"}
          </button>
        </div>
      </div>

      <div className="grid-2">
        <div className="card">
          <div className="card-header">
            <div>
              <h2 className="card-title">Side Lighting (F87 Pro Variants)</h2>
              <p className="card-desc">Independent chassis flank LED strip settings.</p>
            </div>
            {sideCap && <CapabilityBadge state={sideCap.state} />}
          </div>
          <div className="form-grid">
            <div className="field">
              <label htmlFor="side-mode">Mode</label>
              <select
                id="side-mode"
                className="select"
                value={side.mode}
                onChange={(e) => updateSide({ mode: e.target.value as SideLightMode })}
              >
                {SIDE_MODES.map((m) => (
                  <option key={m} value={m}>
                    {m}
                  </option>
                ))}
              </select>
            </div>
            <div className="field">
              <label htmlFor="side-color">Color</label>
              <input
                id="side-color"
                type="color"
                className="input"
                value={rgbToHex(side.color)}
                onChange={(e) => updateSide({ color: hexToRgb(e.target.value) })}
              />
            </div>
            <div className="field">
              <label htmlFor="side-brightness">Brightness ({side.brightness}/4)</label>
              <input
                id="side-brightness"
                type="range"
                min={0}
                max={4}
                value={side.brightness}
                onChange={(e) => updateSide({ brightness: Number(e.target.value) })}
              />
            </div>
            <div className="field">
              <label htmlFor="side-speed">Speed ({side.speed}/4)</label>
              <input
                id="side-speed"
                type="range"
                min={0}
                max={4}
                value={side.speed}
                onChange={(e) => updateSide({ speed: Number(e.target.value) })}
              />
            </div>
          </div>
          <div className="row-actions" style={{ marginTop: 14 }}>
            <label className="row-actions" style={{ fontSize: "0.82rem" }}>
              <input
                type="checkbox"
                checked={confirmSideFlash}
                onChange={(e) => setConfirmSideFlash(e.target.checked)}
              />
              Confirm persistent side light write
            </label>
            <button
              type="button"
              className="btn"
              disabled={!sideAllowed || (!confirmSideFlash && !dryRun) || busy}
              onClick={() =>
                onRunCommand({ kind: "set_side_light", payload: side }, confirmSideFlash)
              }
            >
              {dryRun ? "Dry-Run Side Light" : "Apply Side Light"}
            </button>
          </div>
        </div>

        <div className="card">
          <div className="card-header">
            <div>
              <h2 className="card-title">Reactive Lighting Integrations</h2>
              <p className="card-desc">
                Audio WASAPI & system telemetry streaming require verified live per-key frames.
              </p>
            </div>
          </div>
          <div className="field" style={{ gap: 12 }}>
            <div className="stat-tile">
              <div className="row-actions">
                <strong>Music-Reactive Lighting</strong>
                {musicCap && <CapabilityBadge state={musicCap.state} />}
              </div>
              <span className="card-desc">{musicCap?.notes ?? ""}</span>
              <div className="row-actions" style={{ marginTop: 8 }}>
                <button
                  type="button"
                  className={`btn ${reactiveMode === "music" ? "btn-primary" : ""}`}
                  disabled={!musicAllowed || busy}
                  onClick={() =>
                    onRunCommand(
                      {
                        kind: "set_reactive_mode",
                        payload: reactiveMode === "music" ? "off" : "music",
                      },
                      false
                    )
                  }
                >
                  {dryRun
                    ? "Dry-Run Music Stream"
                    : reactiveMode === "music"
                      ? "Stop Music-Reactive"
                      : "Start Music-Reactive"}
                </button>
              </div>
            </div>
            <div className="stat-tile">
              <div className="row-actions">
                <strong>System Telemetry-Reactive Lighting</strong>
                {telemCap && <CapabilityBadge state={telemCap.state} />}
              </div>
              <span className="card-desc">{telemCap?.notes ?? ""}</span>
              <div className="row-actions" style={{ marginTop: 8 }}>
                <button
                  type="button"
                  className={`btn ${reactiveMode === "telemetry" ? "btn-primary" : ""}`}
                  disabled={!telemAllowed || busy}
                  onClick={() =>
                    onRunCommand(
                      {
                        kind: "set_reactive_mode",
                        payload: reactiveMode === "telemetry" ? "off" : "telemetry",
                      },
                      false
                    )
                  }
                >
                  {dryRun
                    ? "Dry-Run Telemetry Stream"
                    : reactiveMode === "telemetry"
                      ? "Stop Telemetry-Reactive"
                      : "Start CPU Telemetry-Reactive"}
                </button>
              </div>
            </div>
          </div>
        </div>
      </div>
    </>
  );
}
