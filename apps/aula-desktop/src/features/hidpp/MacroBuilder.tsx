import { useState } from "react";
import { KEYS, blockText, blocksToSteps, validateBlocks, keyLabel, type Block, type SavedMacro } from "./macro";

const groups = ["Değiştirici", "Harf", "Rakam", "F tuşları", "Gezinme", "Özel"];

export function MacroBuilder({ initial, onSave, onCancel }: {
  initial?: SavedMacro; onSave: (m: SavedMacro) => void; onCancel: () => void;
}) {
  const [name, setName] = useState(initial?.name ?? "Yeni makro");
  const [blocks, setBlocks] = useState<Block[]>(initial?.blocks ?? []);
  const [repeat, setRepeat] = useState(initial?.repeat ?? 1);
  const [combo, setCombo] = useState<number[]>([]);
  const [delay, setDelay] = useState(100);
  const err = validateBlocks(blocks);
  const move = (i: number, d: number) => setBlocks(b => {
    const j = i + d; if (j < 0 || j >= b.length) return b;
    const c = [...b]; [c[i], c[j]] = [c[j], c[i]]; return c;
  });
  const toggle = (u: number) => setCombo(c => c.includes(u) ? c.filter(x => x !== u) : c.length < 4 ? [...c, u] : c);

  return (
    <div className="card">
      <strong>Makro düzenleyici</strong>
      <div className="row-wrap" style={{ marginTop: 8 }}>
        <input className="input" aria-label="Makro adı" value={name} maxLength={40} onChange={e => setName(e.target.value)} />
        <label>Tekrar <input className="input" type="number" min={1} max={10} value={repeat}
          onChange={e => setRepeat(Math.max(1, Math.min(10, Number(e.target.value) || 1)))} /></label>
      </div>

      <p className="card-desc">1) Tuşlara tıklayarak bir kombinasyon oluşturun (örn. Ctrl + C), 2) "Adım ekle" deyin.</p>
      {groups.map(g => (
        <div className="row-wrap" key={g} style={{ marginBottom: 4 }}>
          <span className="card-desc" style={{ minWidth: 80 }}>{g}</span>
          {KEYS.filter(k => k.group === g).map(k => (
            <button key={k.usage} type="button" className={"btn" + (combo.includes(k.usage) ? " btn-primary" : "")}
              onClick={() => toggle(k.usage)}>{k.label}</button>
          ))}
        </div>
      ))}
      <div className="row-wrap" style={{ marginTop: 8 }}>
        <span>Seçili: <strong>{combo.length ? combo.map(keyLabel).join(" + ") : "—"}</strong></span>
        <button type="button" className="btn" disabled={!combo.length || blocks.length >= 32}
          onClick={() => { setBlocks(b => [...b, { type: "combo", keys: combo }]); setCombo([]); }}>Adım ekle</button>
        <button type="button" className="btn" disabled={!combo.length} onClick={() => setCombo([])}>Temizle</button>
        <input className="input" type="number" min={1} max={30000} value={delay} aria-label="Bekleme (ms)"
          onChange={e => setDelay(Math.max(1, Math.min(30000, Number(e.target.value) || 1)))} />
        <button type="button" className="btn" disabled={blocks.length >= 32}
          onClick={() => setBlocks(b => [...b, { type: "delay", ms: delay }])}>Bekleme ekle (ms)</button>
      </div>

      <ol style={{ marginTop: 10 }}>
        {blocks.length === 0 && <li className="card-desc">Henüz adım yok.</li>}
        {blocks.map((b, i) => (
          <li key={i} className="row-between" style={{ marginBottom: 4 }}>
            <span>{blockText(b)}</span>
            <span className="row-wrap">
              {b.type === "delay" && (
                <input className="input" type="number" min={1} max={30000} value={b.ms} aria-label="Bekleme"
                  onChange={e => setBlocks(bs => bs.map((x, j) => j === i ? { type: "delay", ms: Math.max(1, Math.min(30000, Number(e.target.value) || 1)) } : x))} />
              )}
              <button type="button" className="btn" disabled={i === 0} onClick={() => move(i, -1)} aria-label="Yukarı">↑</button>
              <button type="button" className="btn" disabled={i === blocks.length - 1} onClick={() => move(i, 1)} aria-label="Aşağı">↓</button>
              <button type="button" className="btn btn-danger" onClick={() => setBlocks(bs => bs.filter((_, j) => j !== i))}>Sil</button>
            </span>
          </li>
        ))}
      </ol>
      {err && blocks.length > 0 && <p className="card-desc">{err}</p>}
      <div className="row-wrap">
        <button type="button" className="btn btn-primary" disabled={!!err || !name.trim()}
          onClick={() => onSave({ id: initial?.id ?? `m${Date.now()}`, name: name.trim(), blocks, repeat })}>Makroyu kaydet</button>
        <button type="button" className="btn" onClick={onCancel}>Vazgeç</button>
        <span className="card-desc">{blocksToSteps(blocks).length} iç adım · bu makro klavyeye yazılmaz, bilgisayarda çalışır.</span>
      </div>
    </div>
  );
}
