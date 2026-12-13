import { Volume2, VolumeX, Mic, MicOff, RefreshCw } from "lucide-react";
import type { HardwareActionRequest, PublicAudioEndpointState } from "../../types/systemcore";

interface AudioControlPanelProps {
  endpoints: PublicAudioEndpointState[];
  readOnlyMode: boolean;
  busy: boolean;
  onExecute: (req: HardwareActionRequest) => Promise<void>;
}

export function AudioControlPanel({
  endpoints,
  readOnlyMode,
  busy,
  onExecute,
}: AudioControlPanelProps) {
  const renderEps = endpoints.filter((e) => e.data_flow.toLowerCase() !== "capture");
  const captureEps = endpoints.filter((e) => e.data_flow.toLowerCase() === "capture");

  const renderCard = (ep: PublicAudioEndpointState, isCapture: boolean) => {
    const pct = Math.round(ep.volume_scalar * 100);
    return (
      <div key={ep.endpoint_key} className="card">
        <div className="row-between">
          <div className="row-wrap">
            {isCapture ? <Mic size={16} /> : <Volume2 size={16} />}
            <strong>{ep.label}</strong>
          </div>
          <div className="row-wrap">
            <span className={`badge ${ep.hardware_volume_supported ? "badge-ok" : "badge-info"}`}>
              {ep.hardware_volume_supported ? "Donanım Sesi" : "Windows Yazılım Sesi"}
            </span>
            <span className={`badge ${ep.active ? "badge-ok" : "badge-warn"}`}>
              {ep.active ? "Etkin" : "Etkin Değil"}
            </span>
          </div>
        </div>

        <p className="muted" style={{ marginTop: "0.4rem" }}>
          {isCapture
            ? "Mikrofon ses kaydı yapılmaz; sistem varsayılan aygıtı değiştirilmez ve mikrofon otomatik açılmaz."
            : "Yalnızca seçili çıkış ucu denetlenir; üretici EQ/DSP veya doğrulanmamış alıcı pili üretilmez."}
        </p>

        <div className="field" style={{ marginTop: "0.6rem" }}>
          <label>
            {isCapture ? "Mikrofon Düzeyi" : "Ses Düzeyi"}: <strong>{pct}%</strong>
          </label>
          <input
            type="range"
            min={0}
            max={100}
            value={pct}
            disabled={busy || readOnlyMode || !ep.active}
            onChange={(e) => {
              const scalar = Number(e.target.value) / 100;
              void onExecute({
                kind: "audio_set_volume",
                endpoint_key: ep.endpoint_key,
                volume_scalar: scalar,
              });
            }}
          />
        </div>

        <div className="row-wrap" style={{ marginTop: "0.5rem" }}>
          <button
            type="button"
            className="btn"
            disabled={busy || readOnlyMode || !ep.active}
            onClick={() =>
              void onExecute({
                kind: "audio_set_mute",
                endpoint_key: ep.endpoint_key,
                muted: !ep.muted,
              })
            }
          >
            {ep.muted ? (isCapture ? <MicOff size={14} /> : <VolumeX size={14} />) : isCapture ? <Mic size={14} /> : <Volume2 size={14} />}
            <span style={{ marginLeft: "0.35rem" }}>
              {ep.muted ? "Sessizde (Sesi Aç)" : "Sessize Al"}
            </span>
          </button>

          <button
            type="button"
            className="btn"
            disabled={busy}
            onClick={() =>
              void onExecute({
                kind: "audio_read_state",
                endpoint_key: ep.endpoint_key,
              })
            }
          >
            <RefreshCw size={14} />
            <span style={{ marginLeft: "0.35rem" }}>Geri Oku</span>
          </button>
        </div>
      </div>
    );
  };

  return (
    <section className="stack">
      <div className="card">
        <div className="row-between">
          <h2>Ses ve Mikrofon Denetimi (Windows Core Audio)</h2>
          {readOnlyMode && (
            <span className="badge badge-warn">
              Değişiklik için üst çubuktan &quot;Yazmaların Kilidini Aç&quot; düğmesini kullanın
            </span>
          )}
        </div>
        <p className="muted">
          Çıkış (Render) ve Mikrofon (Capture) uçları ayrı hedefler olarak yönetilir ve her yazma
          sonrası Windows&apos;tan geri okunarak doğrulanır.
        </p>
      </div>

      {endpoints.length === 0 ? (
        <div className="card">
          <p className="muted">Seçili cihaza bağlı etkin Windows Core Audio ucu bulunamadı.</p>
        </div>
      ) : (
        <div className="grid-2">
          {renderEps.map((e) => renderCard(e, false))}
          {captureEps.map((e) => renderCard(e, true))}
        </div>
      )}
    </section>
  );
}
