import type { AulaStateSnapshot } from "../types/aula";

interface Props {
  snapshot: AulaStateSnapshot;
  dryRun: boolean;
  onToggleDryRun: (next: boolean) => void;
  onToggleReadOnly: (readOnly: boolean) => void;
  busy: boolean;
}

export function SettingsSection({
  snapshot,
  dryRun,
  onToggleDryRun,
  onToggleReadOnly,
  busy,
}: Props) {
  return (
    <>
      <div className="card">
        <div className="card-header">
          <div>
            <h2 className="card-title">Oturum Güvenliği ve Yazma Sınırları</h2>
            <p className="card-desc">
              SystemCore klavyeyi otomatik okur ve doğrular, her oturumu salt okunur açar. Yazma için açık bir kilit açma (üst çubukta da bulunur), işlem başına onay, yedekleme ve geri okuma gerekir; doğrulanmamış veya desteklenmeyen işlem kodları Rust katmanında engelli kalır.
            </p>
          </div>
        </div>

        <div className="grid-2">
          <div className="stat-tile">
            <strong>Salt Okunur Oturum Kilidi</strong>
            <span className="card-desc">
              Mevcut durum:{" "}
              <strong>{snapshot.read_only_mode ? "Kilitli (Salt Okunur)" : "Kilit açık"}</strong>
            </span>
            <div className="row-actions" style={{ marginTop: 8 }}>
              <button
                type="button"
                className={`btn ${snapshot.read_only_mode ? "btn-primary" : ""}`}
                disabled={busy}
                onClick={() => onToggleReadOnly(!snapshot.read_only_mode)}
              >
                {snapshot.read_only_mode
                  ? "Doğrulanmış Yazmalar İçin Oturum Kilidini Aç"
                  : "Salt Okunur Modu Yeniden Kilitle"}
              </button>
            </div>
          </div>

          <div className="stat-tile">
            <strong>Dry-Run Çerçeve Denetleyicisi</strong>
            <span className="card-desc">
              Komut aralıklarını, sağlama toplamlarını ve 520 baytlık Feature planlarını donanıma dokunmadan Rust'ta doğrular.
            </span>
            <label className="row-actions" style={{ marginTop: 8, fontSize: "0.85rem" }}>
              <input
                type="checkbox"
                checked={dryRun}
                onChange={(e) => onToggleDryRun(e.target.checked)}
              />
              Dry-Run Modunu Etkinleştir
            </label>
          </div>
        </div>
      </div>

      <div className="card">
        <div className="card-header">
          <h2 className="card-title">Donanım Güvenlik Politikası</h2>
        </div>
        <ul className="card-desc" style={{ lineHeight: 1.7, paddingLeft: 20 }}>
          <li>
            <strong>Üretici Yazılımı Güvenliği:</strong> Bootloader, DFU, ISP ve yazılım yükleme komutları Rust protokol izin listesi tarafından kalıcı olarak engellenir.
          </li>
          <li>
            <strong>Ortak VID:PID Koruması:</strong> `258A:010C` birkaç AULA kartı arasında paylaşılır. Yetenekler yalnızca klavyenin kendi 0x82 parmak izi geçerli oturumda okunduktan sonra etkinleşir ve her yazma bunu yeniden denetler.
          </li>
          <li>
            <strong>Üretici Çakışmasından Kaçınma:</strong> `MI_01&COL05` / `COL06` üzerinde eşzamanlı `HidD_SetFeature` çakışmalarını önlemek için canlı HID yazmalarından önce resmî AULA sürücüsünden çıkın.
          </li>
        </ul>
      </div>
    </>
  );
}
