import { useState } from "react";
import type { HardwareActionPlan, HardwareActionRequest, ReceiverSettings } from "../../types/systemcore";

const effects = ["Kapalı", "Sabit", "Nefes", "Gökkuşağı", "Flaş", "Yağmur", "Renk çarkı", "Dalga", "Yıldız", "Gölge", "Yılan", "Neon", "Tepki", "Sinüs", "Tarama", "Rüzgâr", "Şelale", "Çiçek", "Fırtına"];

interface Props {
  settings: ReceiverSettings;
  mode: "lighting" | "power";
  locked: boolean;
  busy: boolean;
  plan: (request: HardwareActionRequest) => Promise<HardwareActionPlan | null>;
  confirm: (plan: HardwareActionPlan, request: HardwareActionRequest) => Promise<void>;
}

export function ReceiverPanel({settings, mode, locked, busy, plan, confirm}: Props) {
  const [effect, setEffect] = useState(settings.custom || settings.effect > 18 ? -1 : settings.effect);
  const [brightness, setBrightness] = useState(Math.min(4, settings.brightness ?? 3));
  const [speed, setSpeed] = useState(Math.min(4, settings.speed ?? 2));
  const [sleep, setSleep] = useState(String(settings.sleep_seconds / 60));
  const [debounce, setDebounce] = useState(String(settings.debounce_ms));
  const [pending, setPending] = useState<{action: HardwareActionRequest; plan: HardwareActionPlan} | null>(null);
  const [model, setModel] = useState(false);
  const stage = async (action: HardwareActionRequest) => {
    const preview = await plan(action);
    if (preview) setPending({plan: preview, action});
  };
  return <section className="card stack">
    <h2>AULA F87 Pro · 2,4 GHz</h2>
    <p className="muted">Alıcıdan okunan ayarlar · {settings.custom ? "Özel" : effects[settings.effect] ?? settings.effect} · Uyku {settings.sleep_seconds / 60} dk · Tuş gecikmesi {settings.debounce_ms} ms</p>
    <label><input type="checkbox" checked={model} disabled={busy || locked || !!pending} onChange={e => setModel(e.target.checked)} /> Bu alıcıya bağlı klavyenin F87 Pro olduğunu doğruluyorum.</label>
    {locked && <p>Değişiklik yapmak için yazma kilidini açın.</p>}
    <fieldset disabled={locked || !model || busy || !!pending} className="stack">
      {mode === "lighting" ? <>
        <label>Efekt <select value={effect} onChange={e => setEffect(Number(e.target.value))}>
          {effect < 0 && <option value={-1}>Efekt seçin</option>}
          {effects.map((name, i) => <option value={i} key={name}>{name}</option>)}
        </select></label>
        {effect > 0 && <label>Parlaklık {brightness} <input type="range" min={0} max={4} value={brightness} onChange={e => setBrightness(Number(e.target.value))} /></label>}
        {effect > 1 && <label>Hız {speed} <input type="range" min={0} max={4} value={speed} onChange={e => setSpeed(Number(e.target.value))} /></label>}
        <button className="btn" disabled={effect < 0} onClick={() => void stage({kind:"keyboard_lighting", effect, brightness, speed, model_confirmed:model})}>Aydınlatmayı önizle</button>
      </> : <>
        <label>Uyku süresi (dk, 0 kapalı) <input type="number" min={0} max={60} value={sleep} onChange={e => setSleep(e.target.value)} /></label>
        <button className="btn" disabled={!sleep || !Number.isInteger(+sleep) || +sleep < 0 || +sleep > 60} onClick={() => void stage({kind:"keyboard_sleep", minutes:+sleep, model_confirmed:model})}>Uyku ayarını önizle</button>
        <label>Tuş gecikmesi (ms) <input type="number" min={1} max={5} value={debounce} onChange={e => setDebounce(e.target.value)} /></label>
        <button className="btn" disabled={!Number.isInteger(+debounce) || +debounce < 1 || +debounce > 5} onClick={() => void stage({kind:"keyboard_debounce", milliseconds:+debounce, model_confirmed:model})}>Gecikme ayarını önizle</button>
      </>}
    </fieldset>
    {pending && <div className="stack">
      <p>Bu ayar klavye belleğine kaydedilecek. {pending.plan.action_summary}</p>
      <div className="row-wrap">
        <button className="btn btn-primary" disabled={locked || busy} onClick={() => { setPending(null); void confirm(pending.plan, pending.action); }}>Kalıcı değişikliği onayla</button>
        <button className="btn" onClick={() => setPending(null)}>Vazgeç</button>
      </div>
    </div>}
  </section>;
}
