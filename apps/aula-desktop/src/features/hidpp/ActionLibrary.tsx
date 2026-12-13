import { useState } from "react";
import { MacroBuilder } from "./MacroBuilder";
import { chooseShortcutProgram } from "../../api/systemcore";
import { blockText, importLibrary, saveLibrary, type Library, type SavedMacro } from "./macro";

/** Software-managed macro + profile library (local only). */
export function ActionLibrary({ lib, setLib }: { lib: Library; setLib: (l: Library) => void }) {
  const [editing, setEditing] = useState<SavedMacro | "new" | null>(null);
  const [backup, setBackup] = useState("");
  const [msg, setMsg] = useState("");
  const commit = (l: Library) => { saveLibrary(l); setLib(l); };
  const active = lib.profiles.find(p => p.id === lib.active) ?? lib.profiles[0];
  const used = (id: string) => lib.profiles.some(p => Object.values(p.assignments).some(a => a.macroId === id));

  return (
    <div className="card">
      <div className="row-between">
        <strong>Eylem kitaplığı</strong>
        <span className="badge badge-info">Yazılım tarafından yönetilir · klavyeye yazılmaz</span>
      </div>
      <p className="card-desc">Makrolar ve profiller bu bilgisayarda saklanır; SystemCore açıkken özel tuşlar bunları çalıştırır.
        Tuşun donanım ayarları (Fn, host, kalıcı yeniden eşleme) ayrıdır ve aşağıda "Donanım" olarak işaretlidir.</p>

      <div className="row-wrap">
        <label>Profil{" "}
          <select value={active.id} onChange={e => commit({ ...lib, active: e.target.value })}>
            {lib.profiles.map(p => <option key={p.id} value={p.id}>{p.name}</option>)}
          </select>
        </label>
        <button className="btn" onClick={() => {
          const name = window.prompt("Yeni profil adı (örn. Photoshop)")?.trim();
          if (name) { const id = `p${Date.now()}`; commit({ ...lib, profiles: [...lib.profiles, { id, name: name.slice(0, 40), assignments: {} }], active: id }); }
        }}>Yeni profil</button>
        <button className="btn" onClick={() => {
          const name = window.prompt("Profil adı", active.name)?.trim();
          if (name) commit({ ...lib, profiles: lib.profiles.map(p => p.id === active.id ? { ...p, name: name.slice(0, 40) } : p) });
        }}>Yeniden adlandır</button>
        <button className="btn btn-danger" disabled={lib.profiles.length < 2} onClick={() => {
          if (window.confirm(`"${active.name}" profili silinsin mi?`)) {
            const profiles = lib.profiles.filter(p => p.id !== active.id);
            commit({ ...lib, profiles, active: profiles[0].id });
          }
        }}>Profili sil</button>
      </div>
      <div className="row-wrap">
        <span>Bu profil: <strong>{active.exe ? `${active.exe} açıkken otomatik` : "Genel (her uygulamada)"}</strong></span>
        <button className="btn" onClick={async () => {
          const r = await chooseShortcutProgram();
          if (r) commit({ ...lib, profiles: lib.profiles.map(p => p.id === active.id ? { ...p, exe: r[1].toLowerCase() } : p) });
        }}>Uygulamaya bağla…</button>
        {active.exe && <button className="btn" onClick={() => commit({ ...lib, profiles: lib.profiles.map(p => p.id === active.id ? { ...p, exe: undefined } : p) })}>Genel yap</button>}
      </div>
      <p className="card-desc">Uygulamaya bağlı profiller, özel tuşa basıldığında öndeki uygulamaya göre kendiliğinden seçilir; eşleşme yoksa Genel profil çalışır.</p>

      <div style={{ marginTop: 8 }}>
        <strong>Makrolarım</strong>
        {lib.macros.length === 0 && <p className="card-desc">Henüz makro yok.</p>}
        {lib.macros.map(m => (
          <div key={m.id} className="row-between" style={{ marginTop: 4 }}>
            <span>{m.name} <span className="card-desc">· {m.blocks.map(blockText).join(", ")}{m.repeat > 1 ? ` · ×${m.repeat}` : ""}</span></span>
            <span className="row-wrap">
              <button className="btn" onClick={() => setEditing(m)}>Düzenle</button>
              <button className="btn" onClick={() => commit({ ...lib, macros: [...lib.macros, { ...m, id: `m${Date.now()}`, name: `${m.name} (kopya)` }] })}>Kopyala</button>
              <button className="btn btn-danger" onClick={() => {
                if (window.confirm(used(m.id) ? "Bu makro atanmış tuşlarda kullanılıyor; silinirse o atamalar kalkar. Devam?" : "Makro silinsin mi?"))
                  commit({ ...lib, macros: lib.macros.filter(x => x.id !== m.id),
                    profiles: lib.profiles.map(p => ({ ...p, assignments: Object.fromEntries(Object.entries(p.assignments).filter(([, a]) => a.macroId !== m.id)) })) });
              }}>Sil</button>
            </span>
          </div>
        ))}
        {!editing && <button className="btn btn-primary" style={{ marginTop: 6 }} onClick={() => setEditing("new")}>Yeni makro</button>}
      </div>
      {editing && <MacroBuilder initial={editing === "new" ? undefined : editing} onCancel={() => setEditing(null)}
        onSave={m => { commit({ ...lib, macros: [...lib.macros.filter(x => x.id !== m.id), m] }); setEditing(null); }} />}

      <details style={{ marginTop: 8 }}>
        <summary>Yedekle / geri yükle</summary>
        <div className="row-wrap">
          <button className="btn" onClick={() => { setBackup(JSON.stringify(lib, null, 1)); setMsg("Yedek aşağıda; kopyalayıp saklayın."); }}>Yedek oluştur</button>
          <button className="btn" disabled={!backup.trim()} onClick={() => {
            try { commit(importLibrary(backup)); setMsg("Geri yüklendi."); } catch (e) { setMsg(String(e)); }
          }}>Yedekten geri yükle</button>
        </div>
        <textarea className="input" rows={4} style={{ width: "100%" }} value={backup} onChange={e => setBackup(e.target.value)} placeholder="Yedek metni buraya yapıştırın" />
        {msg && <p className="card-desc">{msg}</p>}
        <p className="card-desc">Başlatılacak uygulamalar yalnızca sizin seçtiğiniz .exe dosyalarıdır; yolları bu bilgisayarda yerel olarak saklanır, yedeğe eklenmez.</p>
      </details>
    </div>
  );
}
