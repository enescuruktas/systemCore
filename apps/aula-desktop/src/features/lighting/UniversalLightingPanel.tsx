import { useState } from "react";
import { Palette, Square } from "lucide-react";
import type { HardwareActionRequest, PublicLampArrayState } from "../../types/systemcore";

interface UniversalLightingPanelProps {
  lampArray: PublicLampArrayState;
  readOnlyMode: boolean;
  busy: boolean;
  onExecute: (req: HardwareActionRequest) => Promise<void>;
}

function hexToRgb(hex: string): [number, number, number] {
  const clean = hex.replace("#", "");
  if (clean.length !== 6) return [0, 180, 255];
  return [
    parseInt(clean.slice(0, 2), 16) || 0,
    parseInt(clean.slice(2, 4), 16) || 0,
    parseInt(clean.slice(4, 6), 16) || 0,
  ];
}

export function UniversalLightingPanel({
  lampArray,
  readOnlyMode,
  busy,
  onExecute,
}: UniversalLightingPanelProps) {
  const [colorHex, setColorHex] = useState("#00b4ff");
  const [brightness, setBrightness] = useState(80);
  const [speed, setSpeed] = useState(5);

  const [r, g, b] = hexToRgb(colorHex);
  const brightScalar = brightness / 100;
  const locked = busy || readOnlyMode || !lampArray.is_available;

  return (
    <section className="stack">
      <div className="card">
        <div className="row-between">
          <div className="row-wrap">
            <Palette size={18} />
            <h2>Evrensel Aydınlatma (Windows LampArray)</h2>
          </div>
          <div className="row-wrap">
            <span className={`badge ${lampArray.is_available ? "badge-ok" : "badge-warn"}`}>
              {lampArray.is_available ? "Ön Plan Sahipliği Hazır" : "Windows Sahipliği Kapalı"}
            </span>
            <span className="badge badge-info">{lampArray.lamp_count} Lamba</span>
          </div>
        </div>
        <p className="muted" style={{ marginTop: "0.4rem" }}>
          Aygıt: <strong>{lampArray.display_name}</strong> ({lampArray.kind}, min aralık{" "}
          {lampArray.min_update_interval_ms} ms). Ön plan geçici efektleri sunar; cihaz kapanınca
          veya Windows sahipliği alınca otomatik durur.
        </p>

        <div className="grid-2" style={{ marginTop: "0.75rem" }}>
          <div className="field">
            <label>Renk</label>
            <input
              type="color"
              value={colorHex}
              onChange={(e) => setColorHex(e.target.value)}
            />
          </div>
          <div className="field">
            <label>Parlaklık: {brightness}%</label>
            <input
              type="range"
              min={5}
              max={100}
              value={brightness}
              onChange={(e) => setBrightness(Number(e.target.value))}
            />
          </div>
          <div className="field">
            <label>Efekt Hızı: {speed}</label>
            <input
              type="range"
              min={1}
              max={10}
              value={speed}
              onChange={(e) => setSpeed(Number(e.target.value))}
            />
          </div>
        </div>

        <div className="row-wrap" style={{ marginTop: "0.75rem" }}>
          <button
            type="button"
            className="btn btn-primary"
            disabled={locked}
            onClick={() =>
              void onExecute({
                kind: "lamp_set_static_color",
                r,
                g,
                b,
                brightness: brightScalar,
              })
            }
          >
            Sabit Renk Uygula
          </button>
          <button
            type="button"
            className="btn"
            disabled={locked}
            onClick={() =>
              void onExecute({
                kind: "lamp_set_effect",
                effect: "breathe",
                r,
                g,
                b,
                brightness: brightScalar,
                speed,
              })
            }
          >
            Nefes Efekti
          </button>
          <button
            type="button"
            className="btn"
            disabled={locked}
            onClick={() =>
              void onExecute({
                kind: "lamp_set_effect",
                effect: "wave",
                r,
                g,
                b,
                brightness: brightScalar,
                speed,
              })
            }
          >
            Dalga Efekti
          </button>
          <button
            type="button"
            className="btn"
            disabled={locked}
            onClick={() =>
              void onExecute({
                kind: "lamp_set_audio_reactive",
                enabled: true,
                r,
                g,
                b,
                brightness: brightScalar,
              })
            }
          >
            Sese Duyarlı (Ön Plan)
          </button>
          <button
            type="button"
            className="btn"
            disabled={busy}
            onClick={() => void onExecute({ kind: "lamp_stop" })}
          >
            <Square size={14} />
            <span style={{ marginLeft: "0.3rem" }}>Efekti Durdur</span>
          </button>
        </div>
      </div>
    </section>
  );
}
