import { useState } from "react";
import { CapabilityBadge } from "../components/CapabilityBadge";
import type {
  AulaCommand,
  AulaProfile,
  AulaStateSnapshot,
  MacroDefinition,
  MacroRepeatMode,
  MacroStep,
} from "../types/aula";

interface Props {
  snapshot: AulaStateSnapshot;
  dryRun: boolean;
  onUpdateDraft: (updater: (p: AulaProfile) => AulaProfile) => void;
  onRunCommand: (command: AulaCommand, confirmPersistent: boolean) => void;
  busy: boolean;
}

export function MacrosSection({
  snapshot,
  dryRun,
  onUpdateDraft,
  onRunCommand,
  busy,
}: Props) {
  const [name, setName] = useState("Örnek Kopyalama Makrosu");
  const [repeatKind, setRepeatKind] = useState<MacroRepeatMode["kind"]>("once");
  const [repeatCount, setRepeatCount] = useState(2);
  const [steps, setSteps] = useState<MacroStep[]>([
    { kind: "key_down", hid_usage: 0x06 },
    { kind: "delay_ms", ms: 25 },
    { kind: "key_up", hid_usage: 0x06 },
  ]);
  const [confirmFlash, setConfirmFlash] = useState(false);

  const cap = snapshot.capabilities.find((c) => c.id === "macros");
  const canUpload =
    cap?.state.status === "supported" &&
    (!snapshot.read_only_mode || dryRun);

  const addMacroToProfile = () => {
    const cleanId =
      name
        .toLowerCase()
        .replace(/[^a-z0-9_-]+/g, "-")
        .replace(/^-|-$/g, "") || `macro-${Date.now()}`;
    const repeat_mode: MacroRepeatMode =
      repeatKind === "count"
        ? { kind: "count", count: Math.max(1, Math.min(100, repeatCount)) }
        : ({ kind: repeatKind } as MacroRepeatMode);

    const macro: MacroDefinition = {
      id: cleanId.slice(0, 48),
      name: name.trim() || "İsimsiz Makro",
      repeat_mode,
      steps,
    };

    onUpdateDraft((prev) => ({
      ...prev,
      state_origin: "cached_local",
      macros: [...prev.macros.filter((m) => m.id !== macro.id), macro],
    }));
  };

  const removeMacro = (id: string) => {
    onUpdateDraft((prev) => ({
      ...prev,
      state_origin: "cached_local",
      macros: prev.macros.filter((m) => m.id !== id),
    }));
  };

  return (
    <>
      <div className="card">
        <div className="card-header">
          <div>
            <h2 className="card-title">Makro Düzenleyici</h2>
            <p className="card-desc">
              Doğrulanmış makro dizileri oluşturun (1–64 adım, 1–60000 ms gecikme). Yerel taslak hazırlama
              her zaman açıktır; dahili flash'a yükleme doğrulanmış protokol desteği gerektirir.
            </p>
          </div>
          {cap && <CapabilityBadge state={cap.state} />}
        </div>

        <div className="form-grid">
          <div className="field">
            <label htmlFor="macro-name">Makro Adı</label>
            <input
              id="macro-name"
              className="input"
              value={name}
              onChange={(e) => setName(e.target.value)}
            />
          </div>

          <div className="field">
            <label htmlFor="macro-repeat">Tekrar Modu</label>
            <select
              id="macro-repeat"
              className="select"
              value={repeatKind}
              onChange={(e) =>
                setRepeatKind(e.target.value as MacroRepeatMode["kind"])
              }
            >
              <option value="once">Bir Kez Çalıştır</option>
              <option value="count">Tekrar Sayısı</option>
              <option value="while_held">Basılı Tutulurken</option>
              <option value="toggle">Aç/Kapat</option>
            </select>
          </div>

          {repeatKind === "count" && (
            <div className="field">
              <label htmlFor="macro-count">Sayı (1..100)</label>
              <input
                id="macro-count"
                type="number"
                className="input"
                min={1}
                max={100}
                value={repeatCount}
                onChange={(e) => setRepeatCount(Number(e.target.value))}
              />
            </div>
          )}
        </div>

        <div className="row-actions" style={{ marginTop: 14 }}>
          <button
            type="button"
            className="btn"
            disabled={steps.length >= 64}
            onClick={() =>
              setSteps((s) => [...s, { kind: "key_down", hid_usage: 0x04 }])
            }
          >
            + Tuş Bas (A)
          </button>
          <button
            type="button"
            className="btn"
            disabled={steps.length >= 64}
            onClick={() =>
              setSteps((s) => [...s, { kind: "key_up", hid_usage: 0x04 }])
            }
          >
            + Tuş Bırak (A)
          </button>
          <button
            type="button"
            className="btn"
            disabled={steps.length >= 64}
            onClick={() => setSteps((s) => [...s, { kind: "delay_ms", ms: 50 }])}
          >
            + 50 ms Gecikme
          </button>
          <button type="button" className="btn btn-primary" onClick={addMacroToProfile}>
            Makroyu Yerel Taslağa Kaydet
          </button>
        </div>

        <div className="table-wrap" style={{ marginTop: 14 }}>
          <table className="table">
            <thead>
              <tr>
                <th>#</th>
                <th>Adım Türü</th>
                <th>Değer</th>
                <th>İşlem</th>
              </tr>
            </thead>
            <tbody>
              {steps.map((st, idx) => (
                <tr key={idx}>
                  <td>{idx + 1}</td>
                  <td>{st.kind}</td>
                  <td className="mono">
                    {st.kind === "delay_ms"
                      ? `${st.ms} ms`
                      : `HID 0x${st.hid_usage.toString(16).toUpperCase().padStart(2, "0")}`}
                  </td>
                  <td>
                    <button
                      type="button"
                      className="btn"
                      onClick={() =>
                        setSteps((prev) => prev.filter((_, i) => i !== idx))
                      }
                    >
                      Kaldır
                    </button>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </div>

      <div className="card">
        <div className="card-header">
          <h2 className="card-title">
            Taslaktaki Kayıtlı Makrolar ({snapshot.active_profile.macros.length})
          </h2>
          <label className="row-actions" style={{ fontSize: "0.82rem" }}>
            <input
              type="checkbox"
              checked={confirmFlash}
              onChange={(e) => setConfirmFlash(e.target.checked)}
            />
            Kalıcı flash yüklemeyi onayla
          </label>
        </div>
        <div className="table-wrap">
          <table className="table">
            <thead>
              <tr>
                <th>Ad</th>
                <th>Adımlar</th>
                <th>Tekrar</th>
                <th>İşlemler</th>
              </tr>
            </thead>
            <tbody>
              {snapshot.active_profile.macros.length === 0 ? (
                <tr>
                  <td colSpan={4} className="card-desc">
                    Henüz taslağa makro eklenmedi.
                  </td>
                </tr>
              ) : (
                snapshot.active_profile.macros.map((mac) => (
                  <tr key={mac.id}>
                    <td>{mac.name}</td>
                    <td>{mac.steps.length}</td>
                    <td>{mac.repeat_mode.kind}</td>
                    <td className="row-actions">
                      <button
                        type="button"
                        className="btn btn-primary"
                        disabled={!canUpload || (!confirmFlash && !dryRun) || busy}
                        onClick={() =>
                          onRunCommand(
                            { kind: "apply_macro", payload: mac },
                            confirmFlash
                          )
                        }
                      >
                        {dryRun ? "Deneme: Yükleme" : "Klavyeye Yükle"}
                      </button>
                      <button
                        type="button"
                        className="btn btn-danger"
                        onClick={() => removeMacro(mac.id)}
                      >
                        Sil
                      </button>
                    </td>
                  </tr>
                ))
              )}
            </tbody>
          </table>
        </div>
      </div>
    </>
  );
}
