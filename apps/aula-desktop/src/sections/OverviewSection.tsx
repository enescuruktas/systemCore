import { CapabilityBadge } from "../components/CapabilityBadge";
import { ProvenanceBadge, StateOriginBadge } from "../components/ProvenanceBadge";
import type { AulaCapabilityEntry, AulaCommand, AulaStateSnapshot } from "../types/aula";

interface Props {
  snapshot: AulaStateSnapshot;
  onRefresh: () => void;
  onRunCommand: (command: AulaCommand, confirmPersistent: boolean) => void;
  busy: boolean;
}

export function OverviewSection({ snapshot, onRefresh, onRunCommand, busy }: Props) {
  const { overview, capabilities, active_profile } = snapshot;

  const findCap = (id: AulaCapabilityEntry["id"]) =>
    capabilities.find((c) => c.id === id);

  return (
    <>
      {overview.official_software_warning && (
        <div className="banner banner-warn">
          <span>
            <strong>Çakışma ve Yazma Güvenliği:</strong> {overview.official_software_warning}
          </span>
        </div>
      )}

      {overview.identity_status.kind === "unverified_candidate" ? (
        <div className="banner banner-warn">
          <span>
            <strong>Donanım Kimliği Doğrulanmadı:</strong> {overview.identity_status.reason}.{" "}
            Doğrulama salt okunurdur ve otomatik yeniden denenir; hemen denemek için Keşfi Yenile'yi kullanın.
          </span>
        </div>
      ) : (
        <div className="banner banner-info">
          <span>
            <strong>Donanım Kimliği Doğrulandı:</strong>{" "}
            {overview.identity_status.variant === "f87_pro"
              ? "AULA F87 Pro"
              : overview.identity_status.variant}
            {snapshot.session?.identity_fingerprint
              ? ` (0x82 parmak izi [${snapshot.session.identity_fingerprint}], okundu: ${snapshot.session.verified_at_utc ?? "bu oturum"})`
              : ""}
          </span>
        </div>
      )}

      <div className="card">
        <div className="card-header">
          <div>
            <h2 className="card-title">Bağlı Klavye Özeti</h2>
            <p className="card-desc">
              Klavye kimliği doğrulandığında donanım durumu otomatik okunur; profil rozeti değerlerin klavyeden mi yerel önbellekten mi geldiğini gösterir.
            </p>
          </div>
          <div className="row-actions">
            <button
              type="button"
              className="btn btn-primary"
              disabled={overview.connection_mode !== "usb_wired" || busy}
              onClick={() => onRunCommand({ kind: "read_hardware_state" }, false)}
            >
              {busy ? "Çalışıyor..." : "Donanım Durumunu Yeniden Oku ve Yedekle"}
            </button>
            <button type="button" className="btn" onClick={onRefresh} disabled={busy}>
              {busy ? "Yenileniyor..." : "Keşfi Yenile"}
            </button>
          </div>
        </div>

        <div className="grid-3">
          <div className="stat-tile">
            <span className="stat-label">VID : PID / Ürün</span>
            <span className="stat-value">
              {overview.vid_pid ?? "Bağlı değil"}
            </span>
            <span className="card-desc">
              {overview.product ?? "—"} ({overview.manufacturer ?? "—"})
            </span>
          </div>

          <div className="stat-tile">
            <span className="stat-label">Bağlantı Modu ve Durumu</span>
            <span className="stat-value">{overview.connection_mode}</span>
            <span className="card-desc">Durum: {overview.connection_state}</span>
          </div>

          <div className="stat-tile">
            <span className="stat-label">USB Tanımlayıcı Nominal Hızı</span>
            <div className="row-actions">
              <span className="stat-value">
                {overview.polling_rate_hz.value !== null
                  ? `${overview.polling_rate_hz.value} Hz`
                  : "Kullanılamıyor"}
              </span>
              <ProvenanceBadge provenance={overview.polling_rate_hz.provenance} />
            </div>
            <span className="card-desc">{overview.polling_rate_hz.note ?? ""}</span>
          </div>

          <div className="stat-tile">
            <span className="stat-label">Üretici Yazılımı Sürümü</span>
            <div className="row-actions">
              <span className="stat-value">
                {overview.firmware_version.value ?? "Kullanılamıyor"}
              </span>
              <ProvenanceBadge provenance={overview.firmware_version.provenance} />
            </div>
            <span className="card-desc">{overview.firmware_version.note ?? ""}</span>
          </div>

          <div className="stat-tile">
            <span className="stat-label">Pil Seviyesi</span>
            <div className="row-actions">
              <span className="stat-value">
                {overview.battery_percent.value !== null
                  ? `${overview.battery_percent.value}%`
                  : "Kullanılamıyor"}
              </span>
              <ProvenanceBadge provenance={overview.battery_percent.provenance} />
            </div>
            <span className="card-desc">{overview.battery_percent.note ?? ""}</span>
          </div>

          <div className="stat-tile">
            <span className="stat-label">Etkin Masaüstü Profili</span>
            <div className="row-actions">
              <span className="stat-value">{active_profile.name}</span>
              <StateOriginBadge origin={active_profile.state_origin} />
            </div>
            <span className="card-desc">Güncellendi: {active_profile.updated_at_utc}</span>
          </div>
        </div>
      </div>

      <div className="card">
        <div className="card-header">
          <div>
            <h2 className="card-title">Algılanan HID Kanalları ({overview.channels.length})</h2>
            <p className="card-desc">
              Windows, MI_01 arayüzünü ayrı Top-Level Collection'lara böler. Birden çok koleksiyon 0xFF00:0x0001 değerini paylaşır ve Feature uzunluğuyla (6 B / 520 B) ayırt edilir.
            </p>
          </div>
        </div>

        <div className="table-wrap">
          <table className="table">
            <thead>
              <tr>
                <th>Koleksiyon</th>
                <th>MI</th>
                <th>UsagePage : Usage</th>
                <th>Giriş / Çıkış / Feat (B)</th>
                <th>Feature Erişimi</th>
              </tr>
            </thead>
            <tbody>
              {overview.channels.length === 0 ? (
                <tr>
                  <td colSpan={5} className="card-desc">
                    Bağlı AULA HID kanalı yok.
                  </td>
                </tr>
              ) : (
                overview.channels.map((ch) => (
                  <tr key={ch.device_path}>
                    <td className="mono">{ch.collection_tag}</td>
                    <td>{ch.interface_number ?? "—"}</td>
                    <td className="mono">
                      0x{ch.usage_page.toString(16).toUpperCase().padStart(4, "0")}:0x
                      {ch.usage.toString(16).toUpperCase().padStart(4, "0")}
                    </td>
                    <td className="mono">
                      {ch.input_bytes} / {ch.output_bytes} / {ch.feature_bytes}
                    </td>
                    <td>
                      <CapabilityBadge state={ch.access_state} />
                    </td>
                  </tr>
                ))
              )}
            </tbody>
          </table>
        </div>
      </div>

      <div className="card">
        <div className="card-header">
          <h2 className="card-title">Temel Yetenek Özeti</h2>
        </div>
        <div className="grid-2">
          {(
            [
              "device_discovery",
              "rgb_effects",
              "per_key_rgb",
              "side_lighting",
              "key_remapping",
              "macros",
              "debounce_config",
              "verified_hardware_backup",
            ] as const
          ).map((id) => {
            const cap = findCap(id);
            if (!cap) return null;
            return (
              <div key={id} className="stat-tile">
                <div className="row-actions">
                  <strong>{cap.name}</strong>
                  <CapabilityBadge state={cap.state} />
                </div>
                <span className="card-desc">{cap.notes}</span>
              </div>
            );
          })}
        </div>
      </div>
    </>
  );
}
