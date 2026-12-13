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
              <h2 className="card-title">Pil ve Şarj Telemetrisi</h2>
              <p className="card-desc">
                Tamamen kanıta dayalıdır: kablolu modda asla uydurulmaz veya tahmin edilmez.
              </p>
            </div>
            {batteryCap && <CapabilityBadge state={batteryCap.state} />}
          </div>

          <div className="grid-2">
            <div className="stat-tile">
              <span className="stat-label">Pil Yüzdesi</span>
              <div className="row-actions">
                <span className="stat-value">
                  {snapshot.overview.battery_percent.value !== null
                    ? `${snapshot.overview.battery_percent.value}%`
                    : "Kullanılamıyor"}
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
              <span className="stat-label">Şarj Durumu</span>
              <div className="row-actions">
                <span className="stat-value">
                  {snapshot.overview.battery_charging.value !== null
                    ? snapshot.overview.battery_charging.value
                      ? "Şarj oluyor"
                      : "Şarj olmuyor"
                    : "Kullanılamıyor"}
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
              <h2 className="card-title">USB Tanımlayıcı Yoklama Aralığı</h2>
              <p className="card-desc">
                USB uç nokta tanımlayıcısındaki bInterval değerinden türetilir (bağımsız ölçülmüş gerçek tarama/rapor hızı değildir).
              </p>
            </div>
            {pollingReadCap && <CapabilityBadge state={pollingReadCap.state} />}
          </div>

          <div className="stat-tile" style={{ marginBottom: 12 }}>
            <span className="stat-label">Nominal USB Tanımlayıcı Hızı (bInterval)</span>
            <div className="row-actions">
              <span className="stat-value">
                {snapshot.overview.polling_rate_hz.value !== null
                  ? `${snapshot.overview.polling_rate_hz.value} Hz`
                  : "Kullanılamıyor"}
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
              <strong>Yoklama Hızı Yazma Denetimi</strong>
              {pollingWriteCap && <CapabilityBadge state={pollingWriteCap.state} />}
            </div>
            <span className="card-desc">{pollingWriteCap?.notes ?? ""}</span>
          </div>
        </div>
      </div>

      <div className="card">
        <div className="card-header">
          <div>
            <h2 className="card-title">Debounce, Uyku Zamanlayıcısı ve Güç Yönetimi</h2>
            <p className="card-desc">
              Debounce kademesi (1–5) ve uyku zamanlayıcısı (0–20 dk hazır ayarlar) klavyeden okunur; yedekleme ve geri okuma ile yazılır. F87 Pro'da ayrı bir LED boşta kalma zamanlayıcı kaydı yoktur.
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
              Tuş Debounce Kademesi ({power.debounce_ms}/5)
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
            <label htmlFor="pwr-sleep">Uyku Zamanlayıcısı</label>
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
                  {min === 0 ? "Kapalı (0 dk)" : `${min} dk`}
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
            Kalıcı kayıt yazmayı onaylıyorum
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
            {dryRun ? "Dry-Run Debounce" : "Debounce Uygula"}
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
            {dryRun ? "Dry-Run Uyku Zamanlayıcısı" : "Uyku Zamanlayıcısını Uygula"}
          </button>

        </div>
      </div>
    </>
  );
}
