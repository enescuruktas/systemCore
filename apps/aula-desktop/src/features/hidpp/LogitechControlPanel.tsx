import { useState } from "react";
import { chooseShortcutProgram } from "../../api/systemcore";
import { ActionLibrary } from "./ActionLibrary";
import { buildAction, blocksToSteps, loadLibrary, saveLibrary, type Library, type SavedAssignment } from "./macro";
import type { SoftwareAction } from "../../types/systemcore";
import { BatteryCharging, Keyboard, MousePointer, RefreshCw } from "lucide-react";
import type {
  HardwareActionPlan,
  HardwareActionRequest,
  HidppDeviceState,
} from "../../types/systemcore";
const shortcuts: Record<number, string> = {
  0xbf: "Ekran yakalama", 0x103: "Dikte", 0x106: "Emoji", 0x108: "Emoji paneli", 0x10a: "Ekran alıntısı"
};
const keyNames = ["Caps Lock", "Num Lock", "Scroll Lock", "Insert", "Windows"];
interface LogitechControlPanelProps {
  hidpp: HidppDeviceState;
  readOnlyMode: boolean;
  busy: boolean;
  mode: "keys" | "power" | "mouse";
  onExecute: (req: HardwareActionRequest) => Promise<void>;
  onPlanPersistent: (req: HardwareActionRequest) => Promise<HardwareActionPlan | null>;
  onConfirmPlan: (plan: HardwareActionPlan, req: HardwareActionRequest) => Promise<void>;
}

export function LogitechControlPanel({
  hidpp,
  readOnlyMode,
  busy,
  mode,
  onExecute,
  onPlanPersistent,
  onConfirmPlan,
}: LogitechControlPanelProps) {
  const [lib, setLib] = useState<Library>(loadLibrary);
  const activeProfile = lib.profiles.find(p => p.id === lib.active) ?? lib.profiles[0];
  const record = (id: number, a: SavedAssignment | null) => {
    const assignments = { ...activeProfile.assignments };
    if (a) assignments[id] = a; else delete assignments[id];
    const next = { ...lib, profiles: lib.profiles.map(p => p.id === activeProfile.id ? { ...p, assignments } : p) };
    saveLibrary(next); setLib(next);
    return next;
  };
  const activate = (id: number, next: Library, fallback?: SoftwareAction) => {
    const action = buildAction(next, id) ?? fallback;
    if (action) void onExecute({kind:"hidpp_set_shortcut_diversion", control_id:id, divert:true, remap_control_id:null, action});
  };
  const forget = (id: number) => record(id, null);
  const assign = (id: number, action: SoftwareAction, label: string, macroId?: string) => {
    if (window.confirm(`Bu özel tuş, SystemCore açık olduğu sürece şunu çalıştıracak: ${label}. Donanıma kalıcı yazılmaz. Devam edilsin mi?`)) {
      const kind = action.kind as "power" | "macro" | "launch";
      activate(id, record(id, { kind, label, macroId, program: action.kind === "launch" ? action.program : undefined }), action);
    }
  };
  const [pendingPlan, setPendingPlan] = useState<{
    plan: HardwareActionPlan;
    req: HardwareActionRequest;
  } | null>(null);

  const stagePersistent = async (req: HardwareActionRequest) => {
    const plan = await onPlanPersistent(req);
    if (plan) {
      setPendingPlan({ plan, req });
    }
  };
  const active = hidpp.active_shortcut != null;
  const locked = busy || active || readOnlyMode;
  const level = ({1:"Kritik", 2:"Düşük", 4:"İyi", 8:"Dolu"} as Record<number,string>)[hidpp.battery?.level_flags ?? 0];
  return (
    <section className="stack">
      <div className="card">
        <div className="row-between">
          <div className="row-wrap">
            {mode === "mouse" ? <MousePointer size={18} /> : <Keyboard size={18} />}
            <h2>
              {hidpp.device_name ?? "Logitech HID++ 2.0"} (HID++ {hidpp.protocol_version})
            </h2>
          </div>
          <div className="row-wrap">
            <span className="badge badge-ok">
              {Object.keys(hidpp.discovered_features).length} özellik bulundu
            </span>
            <button
              type="button"
              className="btn"
              disabled={busy || active}
              onClick={() =>
                void onExecute({
                  kind: "hidpp_inspect_device",
                  slot_index: hidpp.device_index === 0xff || hidpp.device_index === 0 ? null : hidpp.device_index,
                })
              }
            >
              <RefreshCw size={14} />
              <span style={{ marginLeft: "0.35rem" }}>Aygıtı Yenile</span>
            </button>
          </div>
        </div>
        {hidpp.firmware_versions.length > 0 && (
          <p className="muted" style={{ marginTop: "0.35rem" }}>
            Firmware: {hidpp.firmware_versions.join(" · ")}
          </p>
        )}
        {active && <p role="status">Aktif yazılım kısayolu çalışıyor. Önceki işlevi geri yüklemek ve diğer ayarları açmak için üstteki kilit düğmesini kullanın.</p>}
        {hidpp.feature_versions && <details>
          <summary>Gelişmiş aygıt ayrıntıları (HID++ özellik sürümleri)</summary>
          <p className="muted">{Object.entries(hidpp.feature_versions).map(([id,v]) => "0x" + Number(id).toString(16).padStart(4,"0").toUpperCase() + " v" + v).join(" · ")}</p>
        </details>}
      </div>

      {pendingPlan && (
        <div className="card" style={{ borderColor: "#f59e0b" }}>
          <div className="row-between">
            <strong>Kalıcı Yazma Onayı (Cihaza Kaydet)</strong>
            <span className="badge badge-warn">Tek Kullanımlık Plan</span>
          </div>
          <p className="muted" style={{ marginTop: "0.35rem" }}>
            {pendingPlan.plan.action_summary} — Plan Hash: <code>{pendingPlan.plan.plan_hash.slice(0, 12)}</code>
          </p>
          <div className="row-wrap" style={{ marginTop: "0.5rem" }}>
            <button
              type="button"
              className="btn btn-primary"
              disabled={locked}
              onClick={() => {
                const current = pendingPlan;
                setPendingPlan(null);
                void onConfirmPlan(current.plan, current.req);
              }}
            >
              Cihaza Kaydet (Onayla)
            </button>
            <button
              type="button"
              className="btn"
              disabled={busy}
              onClick={() => setPendingPlan(null)}
            >
              İptal
            </button>
          </div>
        </div>
      )}

      {mode === "power" && (
        <>
          {hidpp.battery && (
            <div className="card">
              <div className="row-between">
                <div className="row-wrap">
                  <BatteryCharging size={16} />
                  <strong>Pil Durumu (Donanım)</strong>
                </div>
                <span className="badge badge-ok">
                  {hidpp.battery.percent !== null && hidpp.battery.percent !== undefined
                    ? `${hidpp.battery.percent}%`
                    : level ?? "Bilinmiyor"}{" "}
                  · {hidpp.battery.charging_status}
                </span>
              </div>
            </div>
          )}

          {hidpp.host_count > 0 && (
            <div className="card">
              <div className="row-between">
                <strong>Easy-Switch Kanalları (Donanım)</strong>
                <span className="badge badge-info">
                Etkin kanal {hidpp.current_host == null ? "?" : hidpp.current_host + 1} / {hidpp.host_count}
                </span>
              </div>
              <div className="row-wrap" style={{ marginTop: "0.6rem" }}>
                {hidpp.hosts.map((h) => (
                  <button
                    key={h.slot_index}
                    type="button"
                    className={`btn ${hidpp.current_host === h.slot_index ? "btn-primary" : ""}`}
                  disabled={locked || h.paired === false || h.slot_index === hidpp.current_host || !hidpp.discovered_features[0x1814]}
                  onClick={() => {
                    if (window.confirm("Kanal değiştiğinde bu bilgisayarla bağlantı kesilebilir. Devam edilsin mi?"))
                      void onExecute({ kind: "hidpp_switch_host", host_index: h.slot_index });
                  }}
                  >
                    Kanal {h.slot_index + 1}
                  {h.paired === false ? " (boş)" : h.paired ? " (eşleştirilmiş)" : ""}
                  </button>
                ))}
              </div>
            </div>
          )}

          {hidpp.bolt_slots.length > 0 && (
            <div className="card">
              <strong>Logi Bolt Alıcı Yuvaları (Yalıtılmış Hedefleme)</strong>
              <div className="row-wrap" style={{ marginTop: "0.5rem" }}>
                {hidpp.bolt_slots.map((s) => (
                  <button
                    key={s.slot_index}
                    type="button"
                    className={`btn ${hidpp.device_index === s.slot_index ? "btn-primary" : ""}`}
                    disabled={busy}
                    onClick={() =>
                      void onExecute({
                        kind: "hidpp_inspect_device",
                        slot_index: s.slot_index,
                      })
                    }
                  >
                    Yuva {s.slot_index}: {s.device_name ?? "Logitech Aygıt"}
                  </button>
                ))}
              </div>
            </div>
          )}
        </>
      )}

      {mode === "keys" && (
        <>
          {hidpp.fn_lock && (
            <div className="card">
              <div className="row-between">
                <strong>Fn Kilidi / İşlev Tuşu Modu (Donanım)</strong>
                <span className="badge badge-ok">
                  {hidpp.fn_lock.fn_inverted ? "F1–F12 Birincil" : "Medya Kısayolları Birincil"}
                </span>
              </div>
              <div className="row-wrap" style={{ marginTop: "0.6rem" }}>
                <button
                  type="button"
                  className="btn btn-primary"
                  disabled={locked}
                  onClick={() =>
                    void stagePersistent({
                      kind: "hidpp_set_fn_lock",
                      host_index: hidpp.fn_lock!.host_index,
                      fn_inverted: !hidpp.fn_lock!.fn_inverted,
                      persistent: true,
                    })
                  }
                >
                  {hidpp.fn_lock.fn_inverted ? "Medya Moduna Geç" : "F1–F12 Moduna Geç"} (Kalıcı)
                </button>
                {hidpp.original_fn != null && hidpp.original_fn !== hidpp.fn_lock.fn_inverted &&
                  <button className="btn" disabled={locked} onClick={() => void stagePersistent({kind:"hidpp_set_fn_lock", host_index:hidpp.fn_lock!.host_index, fn_inverted:hidpp.original_fn!, persistent:true})}>İlk Fn ayarını geri yükle</button>}
              </div>
            </div>
          )}

          {hidpp.os_platforms.length > 0 && (
            <div className="card">
              <div className="row-between">
                <strong>İşletim Sistemi Düzeni (Donanım)</strong>
                <span className="badge badge-info">
                Seçili düzen {hidpp.os_platforms.find(o => o.index === hidpp.current_os_platform)?.label ?? hidpp.current_os_platform ?? "?"}
                </span>
              </div>
              <div className="row-wrap" style={{ marginTop: "0.6rem" }}>
                {hidpp.os_platforms.map((os) => (
                  <button
                    key={os.index}
                    type="button"
                    className={`btn ${hidpp.current_os_platform === os.index ? "btn-primary" : ""}`}
                    disabled={locked || hidpp.current_os_platform === os.index}
                    onClick={() =>
                      void stagePersistent({
                        kind: "hidpp_set_os_layout",
                      host_index: 0xff,
                        os_platform_index: os.index,
                      })
                    }
                  >
                    {os.label}{hidpp.original_os === os.index ? " (ilk ayar)" : ""}
                  </button>
                ))}
              </div>
            </div>
          )}

          {!!hidpp.disableable_keys_mask && hidpp.disabled_keys_mask != null && (
            <div className="card">
              <div className="row-between">
                <strong>Tuş Devre Dışı Bırakma (Donanım)</strong>
                <span className="badge badge-info">
                  Maske: 0x{(hidpp.disabled_keys_mask ?? 0).toString(16).toUpperCase()}
                </span>
              </div>
              <div className="row-wrap" style={{ marginTop: "0.6rem" }}>
                {Array.from({length: 8}, (_, i) => 1 << i).filter(bit => bit & hidpp.disableable_keys_mask!).map(bit =>
                  <button key={bit} className="btn" disabled={locked}
                    onClick={() => void stagePersistent({kind:"hidpp_set_disabled_keys", disabled_mask:hidpp.disabled_keys_mask! ^ bit})}>
                    {keyNames[Math.log2(bit)] ?? "0x" + bit.toString(16)} · {(hidpp.disabled_keys_mask! & bit) ? "Etkinleştir" : "Devre dışı bırak"}
                  </button>
                )}
                {hidpp.original_mask != null && hidpp.original_mask !== hidpp.disabled_keys_mask &&
                  <button className="btn" disabled={locked} onClick={() => void stagePersistent({kind:"hidpp_set_disabled_keys", disabled_mask:hidpp.original_mask!})}>İlk tuş ayarlarını geri yükle</button>}
              </div>
            </div>
          )}
          {hidpp.k380s && <ActionLibrary lib={lib} setLib={setLib} />}
          {hidpp.k380s && hidpp.controls.filter(({info,diverted,persistent_remap,remapped_cid}) =>
            shortcuts[info.control_id] && info.divertable && (info.flags & 0x89) === 0 && (info.flags & 6) !== 0 &&
            !diverted && !persistent_remap && (remapped_cid == null || remapped_cid === info.control_id)
          ).map(({info}) => {
            const saved = activeProfile.assignments[info.control_id];
            return (
            <div className="card" key={"action" + info.control_id}>
              <div className="row-between">
                <strong>{shortcuts[info.control_id]}</strong>
                <span className="badge badge-info">Yazılım eylemi · geçici (uygulama açıkken)</span>
              </div>
              <p className="card-desc">Profil "{activeProfile.name}": {saved ? saved.label : "atama yok"}</p>
              <span className="row-wrap">
                <button className="btn" disabled={locked} onClick={() => assign(info.control_id, {kind:"power"}, "SystemCore güç sayfası")}>Güç sayfası</button>
                <button className="btn" disabled={locked} onClick={async () => {
                  const r = await chooseShortcutProgram();
                  if (r) assign(info.control_id, {kind:"launch", program:r[0]}, `Uygulama: ${r[1]}`);
                }}>Uygulama başlat…</button>
                <select disabled={locked || lib.macros.length === 0} value="" aria-label="Makro ata"
                  onChange={e => {
                    const m = lib.macros.find(x => x.id === e.target.value);
                    if (m) assign(info.control_id, {kind:"macro", steps:blocksToSteps(m.blocks), repeat:m.repeat}, `Makro: ${m.name}`, m.id);
                  }}>
                  <option value="">{lib.macros.length ? "Makro ata…" : "Önce makro oluşturun"}</option>
                  {lib.macros.map(m => <option key={m.id} value={m.id}>{m.name}</option>)}
                </select>
                {buildAction(lib, info.control_id) && <button className="btn" disabled={locked} onClick={() => { if (window.confirm("Kayıtlı atamalar bu tuşa etkinleştirilsin mi? Donanıma kalıcı yazılmaz.")) activate(info.control_id, lib); }}>Kayıtlı atamaları etkinleştir</button>}
                {saved && <button className="btn btn-danger" onClick={() => forget(info.control_id)}>Kaydı sil</button>}
              </span>
            </div>);
          })}
          {hidpp.controls.filter(c => c.info.remappable && !c.diverted && !c.persistent_remap).map(c => (
            <label className="card row-between" key={c.info.control_id}>
              <span>{shortcuts[c.info.control_id] ?? `Kısayol 0x${c.info.control_id.toString(16)}`} · Donanım geçici eşleme</span>
              <select disabled={locked}
                value={c.remapped_cid ?? c.info.control_id}
                onChange={e => void onExecute({kind:"hidpp_set_shortcut_diversion", control_id:c.info.control_id,
                  divert:false, remap_control_id:Number(e.target.value)})}>
                {hidpp.controls.filter(d => d.info.control_id === c.info.control_id ||
                  (d.info.group >= 1 && d.info.group <= 8 && (c.info.group_mask & (1 << (d.info.group - 1)))))
                  .map(d => <option key={d.info.control_id} value={d.info.control_id}>
                    {d.info.control_id === c.info.control_id ? "Varsayılan" : shortcuts[d.info.control_id] ?? "CID 0x" + d.info.control_id.toString(16)}
                    {(c.original_cid ?? c.info.control_id) === d.info.control_id ? " (ilk ayar)" : ""}
                  </option>)}
              </select>
            </label>
          ))}
        </>
      )}

      {mode === "mouse" && hidpp.dpi && (
        <div className="card">
          <div className="row-between">
            <strong>Fare DPI Ayarı (0x2201 AdjustableDpi)</strong>
            <span className="badge badge-ok">Etkin: {hidpp.dpi.current_dpi} DPI</span>
          </div>
          <div className="row-wrap" style={{ marginTop: "0.6rem" }}>
            {hidpp.dpi.supported_dpis.map((dpiVal) => (
              <button
                key={dpiVal}
                type="button"
                className={`btn ${hidpp.dpi!.current_dpi === dpiVal ? "btn-primary" : ""}`}
                disabled={busy || readOnlyMode}
                onClick={() =>
                  void onExecute({
                    kind: "hidpp_set_mouse_dpi",
                    sensor_index: hidpp.dpi!.sensor_index,
                    dpi: dpiVal,
                  })
                }
              >
                {dpiVal} DPI
              </button>
            ))}
          </div>
        </div>
      )}
    </section>
  );
}