import { useState } from "react";
import { CapabilityBadge } from "../components/CapabilityBadge";
import { KeyboardCanvas } from "../components/KeyboardCanvas";
import type {
  AulaCommand,
  AulaProfile,
  AulaStateSnapshot,
  KeyAction,
  KeyLayer,
  KeyPosition,
} from "../types/aula";

interface Props {
  snapshot: AulaStateSnapshot;
  layout: KeyPosition[];
  dryRun: boolean;
  onUpdateDraft: (updater: (p: AulaProfile) => AulaProfile) => void;
  onRunCommand: (command: AulaCommand, confirmPersistent: boolean) => void;
  busy: boolean;
}

const COMMON_HID_USAGES: Array<{ label: string; usage: number }> = [
  { label: "A (0x04)", usage: 0x04 },
  { label: "B (0x05)", usage: 0x05 },
  { label: "C (0x06)", usage: 0x06 },
  { label: "Enter (0x28)", usage: 0x28 },
  { label: "Escape (0x29)", usage: 0x29 },
  { label: "Space (0x2C)", usage: 0x2c },
  { label: "F13 (0x68)", usage: 0x68 },
  { label: "F14 (0x69)", usage: 0x69 },
];

export function KeyConfigSection({
  snapshot,
  layout,
  dryRun,
  onUpdateDraft,
  onRunCommand,
  busy,
}: Props) {
  const [layer, setLayer] = useState<KeyLayer>("base");
  const [selectedKey, setSelectedKey] = useState<KeyPosition | null>(layout[0] ?? null);
  const [actionKind, setActionKind] = useState<KeyAction["kind"]>("standard");
  const [hidUsage, setHidUsage] = useState<number>(0x04);
  const [macroId, setMacroId] = useState<string>(
    snapshot.active_profile.macros[0]?.id ?? ""
  );
  const [confirmFlash, setConfirmFlash] = useState(false);

  const cap = snapshot.capabilities.find((c) =>
    layer === "fn" ? c.id === "fn_layer_remap" : c.id === "key_remapping"
  );
  const canApply =
    cap?.state.status === "supported" &&
    (!snapshot.read_only_mode || dryRun);

  const layerBindings = snapshot.active_profile.keymap.bindings.filter(
    (b) => b.layer === layer
  );

  const saveBindingDraft = () => {
    if (!selectedKey || selectedKey.is_function_key) return;
    let action: KeyAction;
    if (actionKind === "disabled") {
      action = { kind: "disabled" };
    } else if (actionKind === "macro_ref") {
      if (!macroId) return;
      action = { kind: "macro_ref", macro_id: macroId };
    } else if (actionKind === "consumer") {
      action = { kind: "consumer", usage_id: 0x00cd };
    } else {
      action = { kind: "standard", hid_usage: hidUsage };
    }

    onUpdateDraft((prev) => {
      const rest = prev.keymap.bindings.filter(
        (b) => !(b.key_id === selectedKey.id && b.layer === layer)
      );
      return {
        ...prev,
        state_origin: "cached_local",
        keymap: {
          bindings: [...rest, { key_id: selectedKey.id, layer, action }],
        },
      };
    });
  };

  const clearBinding = (keyId: string) => {
    onUpdateDraft((prev) => ({
      ...prev,
      state_origin: "cached_local",
      keymap: {
        bindings: prev.keymap.bindings.filter(
          (b) => !(b.key_id === keyId && b.layer === layer)
        ),
      },
    }));
  };

  return (
    <div className="card">
      <div className="card-header">
        <div>
          <h2 className="card-title">Etkileşimli 87 Tuş Yeniden Atama ve Katmanlar</h2>
          <p className="card-desc">
            Atamaları yapılandırmak için bir tuş ve katman seçin. Fiziksel Fn tuşu koruması
            Rust doğrulamasıyla uygulanır.
          </p>
        </div>
        <div className="row-actions">
          <button
            type="button"
            className={`btn ${layer === "base" ? "btn-primary" : ""}`}
            onClick={() => setLayer("base")}
          >
            Temel Katman
          </button>
          <button
            type="button"
            className={`btn ${layer === "fn" ? "btn-primary" : ""}`}
            onClick={() => setLayer("fn")}
          >
            Fn Katmanı
          </button>
          {cap && <CapabilityBadge state={cap.state} />}
        </div>
      </div>

      <KeyboardCanvas
        keys={layout}
        selectedKeyId={selectedKey?.id ?? null}
        onSelectKey={setSelectedKey}
        bindings={layerBindings}
      />

      <div className="form-grid" style={{ marginTop: 16 }}>
        <div className="field">
          <label>Seçili Tuş</label>
          <div className="input">
            {selectedKey
              ? `${selectedKey.label} (${selectedKey.id})${
                  selectedKey.is_function_key ? " [Korumalı Fn]" : ""
                }`
              : "Yok"}
          </div>
        </div>

        <div className="field">
          <label htmlFor="bind-kind">Eylem Türü</label>
          <select
            id="bind-kind"
            className="select"
            value={actionKind}
            onChange={(e) => setActionKind(e.target.value as KeyAction["kind"])}
          >
            <option value="standard">Standart Tuş Kodu</option>
            <option value="consumer">Medya Oynat/Duraklat (0x00CD)</option>
            <option value="macro_ref">Makro Ata</option>
            <option value="disabled">Tuşu Devre Dışı Bırak</option>
          </select>
        </div>

        {actionKind === "standard" && (
          <div className="field">
            <label htmlFor="bind-usage">Hedef HID Tuş Kodu</label>
            <select
              id="bind-usage"
              className="select"
              value={hidUsage}
              onChange={(e) => setHidUsage(Number(e.target.value))}
            >
              {COMMON_HID_USAGES.map((item) => (
                <option key={item.usage} value={item.usage}>
                  {item.label}
                </option>
              ))}
            </select>
          </div>
        )}

        {actionKind === "macro_ref" && (
          <div className="field">
            <label htmlFor="bind-macro">Makro</label>
            <select
              id="bind-macro"
              className="select"
              value={macroId}
              onChange={(e) => setMacroId(e.target.value)}
            >
              {snapshot.active_profile.macros.length === 0 ? (
                <option value="">Henüz makro oluşturulmadı</option>
              ) : (
                snapshot.active_profile.macros.map((m) => (
                  <option key={m.id} value={m.id}>
                    {m.name}
                  </option>
                ))
              )}
            </select>
          </div>
        )}
      </div>

      <div className="row-actions" style={{ marginTop: 14 }}>
        <button
          type="button"
          className="btn"
          disabled={!selectedKey || selectedKey.is_function_key}
          onClick={saveBindingDraft}
        >
          Tuş Atamasını Taslağa Ekle
        </button>

        {selectedKey && (
          <button
            type="button"
            className="btn"
            onClick={() => clearBinding(selectedKey.id)}
          >
            Seçili Tuşu Sıfırla
          </button>
        )}

        <label className="row-actions" style={{ fontSize: "0.82rem" }}>
          <input
            type="checkbox"
            checked={confirmFlash}
            onChange={(e) => setConfirmFlash(e.target.checked)}
          />
          Kalıcı flash yazmayı onayla
        </label>

        <button
          type="button"
          className="btn btn-primary"
          disabled={!canApply || (!confirmFlash && !dryRun) || busy}
          onClick={() =>
            onRunCommand(
              { kind: "apply_keymap", payload: snapshot.active_profile.keymap },
              confirmFlash
            )
          }
        >
          {dryRun ? "Deneme: Tuş Haritası Planı" : "Tuş Haritasını Flash'a Yaz"}
        </button>
      </div>
    </div>
  );
}
