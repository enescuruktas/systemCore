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
  { value: "off", label: "Kapalı (LED'ler Devre Dışı)" },
  { value: "static", label: "Sabit (Her Zaman Açık)" },
  { value: "breathing", label: "Nefes Alma" },
  { value: "rainbow_wave", label: "Gökkuşağı" },
  { value: "reactive_single", label: "Parlayıp Sönme" },
  { value: "raindrop", label: "Yağmur Damlaları" },
  { value: "reactive_ripple", label: "Dalgacıklar" },
  { value: "starlight", label: "Yanıp Sönen Yıldızlar" },
  { value: "snake", label: "Retro Yılan" },
  { value: "neon_stream", label: "Neon Akışı" },
  { value: "aurora", label: "Reaktif (Gölge)" },
  { value: "sine_wave", label: "Sinüs Dalgası" },
  { value: "vortex", label: "Yel Değirmeni" },
  { value: "spectrum_cycle", label: "Renk Şelalesi" },
  { value: "fireworks", label: "Çiçek Açma" },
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
            <h2 className="card-title">Genel RGB Aydınlatma</h2>
            <p className="card-desc">
              F87 Pro kablolu 0x04/0x0A, klavyenin dahili belleğini doğrudan günceller; otomatik
              yazma öncesi yedekleme ve geri okuma doğrulaması içerir.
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
                  ? "Desteklenmiyor:"
                  : rgbCap.state.status === "access_denied"
                    ? "Erişim Reddedildi:"
                    : "Kimlik Doğrulaması Bekleniyor:"}
              </strong>{" "}
              {rgbCap.state.reason} Yerel profil taslakları düzenlenebilir kalır; donanım kontrolleri
              devre dışı kalır.
            </span>
          </div>
        )}
        {rgbCap && rgbCap.state.status === "supported" && snapshot.read_only_mode && !dryRun && (
          <div className="banner banner-info" style={{ marginBottom: 14 }}>
            <span>
              Donanım yazmaları bu oturum için kilitli. Etkinleştirmek için üst çubuktaki <strong>Yazmaların Kilidini Aç</strong>
              düğmesini kullanın; kalıcı yazmalar yine de işlem başına onay gerektirir.
            </span>
          </div>
        )}

        <div className="form-grid">
          <div className="field">
            <label htmlFor="rgb-effect">Donanım Efekti</label>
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
            <label htmlFor="rgb-brightness">Parlaklık ({lighting.brightness}/4)</label>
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
            <label htmlFor="rgb-speed">Hız ({lighting.speed}/4)</label>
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
            <label htmlFor="rgb-color">Ana Renk</label>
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
            <label htmlFor="rgb-rainbow">Palet Modu</label>
            <select
              id="rgb-rainbow"
              className="select"
              value={lighting.rainbow_mode ? "rainbow" : "custom"}
              onChange={(e) =>
                updateLighting({ rainbow_mode: e.target.value === "rainbow" })
              }
            >
              <option value="rainbow">Gökkuşağı Döngüsü</option>
              <option value="custom">Özel Tek Renk</option>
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
            Klavye belleğine yazmayı onayla (otomatik yedek + geri okuma)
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
            {dryRun ? "Deneme: Aydınlatma Yazma" : "Uygula ve Klavyeye Yaz"}
          </button>
        </div>
      </div>

      <div className="card">
        <div className="card-header">
          <div>
            <h2 className="card-title">Tuş Başına RGB Matris Düzenleyici</h2>
            <p className="card-desc">
              87 tuşlu düzende bir tuş seçerek tuş başına özel taslak renkler atayın.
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
            Seçili tuş:{" "}
            <strong>{selectedKey ? `${selectedKey.label} (${selectedKey.id})` : "Yok"}</strong>
          </span>
          {selectedKey && (
            <input
              aria-label="Seçili tuş rengi"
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
            {dryRun ? "Deneme: Tuş Başına" : "Tuş Başına Önizleme"}
          </button>
          <label className="row-actions" style={{ fontSize: "0.82rem" }}>
            <input
              type="checkbox"
              checked={confirmPerKeyFlash}
              onChange={(e) => setConfirmPerKeyFlash(e.target.checked)}
            />
            Kalıcı tuş başına yazmayı onayla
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
            {dryRun ? "Deneme: Tuş Başına Yazma" : "Tuş Başına Renkleri Klavyeye Yaz"}
          </button>
        </div>
      </div>

      <div className="grid-2">
        <div className="card">
          <div className="card-header">
            <div>
              <h2 className="card-title">Yan Aydınlatma (F87 Pro Varyantları)</h2>
              <p className="card-desc">Gövde yan LED şeridi için bağımsız ayarlar.</p>
            </div>
            {sideCap && <CapabilityBadge state={sideCap.state} />}
          </div>
          <div className="form-grid">
            <div className="field">
              <label htmlFor="side-mode">Mod</label>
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
              <label htmlFor="side-color">Renk</label>
              <input
                id="side-color"
                type="color"
                className="input"
                value={rgbToHex(side.color)}
                onChange={(e) => updateSide({ color: hexToRgb(e.target.value) })}
              />
            </div>
            <div className="field">
              <label htmlFor="side-brightness">Parlaklık ({side.brightness}/4)</label>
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
              <label htmlFor="side-speed">Hız ({side.speed}/4)</label>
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
              Kalıcı yan ışık yazmayı onayla
            </label>
            <button
              type="button"
              className="btn"
              disabled={!sideAllowed || (!confirmSideFlash && !dryRun) || busy}
              onClick={() =>
                onRunCommand({ kind: "set_side_light", payload: side }, confirmSideFlash)
              }
            >
              {dryRun ? "Deneme: Yan Işık" : "Yan Işığı Uygula"}
            </button>
          </div>
        </div>

        <div className="card">
          <div className="card-header">
            <div>
              <h2 className="card-title">Reaktif Aydınlatma Entegrasyonları</h2>
              <p className="card-desc">
                Ses (WASAPI) ve sistem telemetrisi akışı, doğrulanmış canlı tuş başına kareler gerektirir.
              </p>
            </div>
          </div>
          <div className="field" style={{ gap: 12 }}>
            <div className="stat-tile">
              <div className="row-actions">
                <strong>Müziğe Duyarlı Aydınlatma</strong>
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
                    ? "Deneme: Müzik Akışı"
                    : reactiveMode === "music"
                      ? "Müziğe Duyarlı Modu Durdur"
                      : "Müziğe Duyarlı Modu Başlat"}
                </button>
              </div>
            </div>
            <div className="stat-tile">
              <div className="row-actions">
                <strong>Sistem Telemetrisine Duyarlı Aydınlatma</strong>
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
                    ? "Deneme: Telemetri Akışı"
                    : reactiveMode === "telemetry"
                      ? "Telemetriye Duyarlı Modu Durdur"
                      : "CPU Telemetrisine Duyarlı Modu Başlat"}
                </button>
              </div>
            </div>
          </div>
        </div>
      </div>
    </>
  );
}
