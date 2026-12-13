import { useState } from "react";
import { ProvenanceBadge } from "../../components/ProvenanceBadge";
import type { AppSnapshot, DeviceCategory, PublicDeviceSummary } from "../../types/systemcore";

interface Props {
  snapshot: AppSnapshot;
  busy: boolean;
  onDiscover: (includeUnpaired: boolean) => void;
  onSelectAndAnalyze: (runtimeId: string, allowUncached: boolean) => void;
  onReconnect: () => void;
  onForget: (bindingId: string) => void;
  onCancel: () => void;
}

type CategoryFilter = DeviceCategory | "all";

const CATEGORY_TABS: Array<{ id: CategoryFilter; label: string }> = [
  { id: "keyboard", label: "Klavyeler" },
  { id: "mouse", label: "Fareler" },
  { id: "headset", label: "Kulaklıklar" },
  { id: "all", label: "Tüm Çevre Birimleri" },
];

function transportLabel(t: PublicDeviceSummary["transport"]): string {
  switch (t) {
    case "usb":
      return "USB Kablolu";
    case "receiver":
      return "2.4 GHz Alıcı";
    case "bluetooth_classic":
      return "Klasik Bluetooth";
    case "bluetooth_le":
      return "Bluetooth LE";
    default:
      return "Bilinmiyor";
  }
}

export function DeviceSelectionView({
  snapshot,
  busy,
  onDiscover,
  onSelectAndAnalyze,
  onReconnect,
  onForget,
  onCancel,
}: Props) {
  const [categoryFilter, setCategoryFilter] = useState<CategoryFilter>("keyboard");
  const [showInternal, setShowInternal] = useState(false);

  const peripherals = snapshot.discovered_devices.filter(
    (d) => d.device_role === "peripheral"
  );
  const internalDevices = snapshot.discovered_devices.filter(
    (d) => d.device_role !== "peripheral"
  );

  const filteredPeripherals = peripherals.filter((d) =>
    categoryFilter === "all" ? true : d.category === categoryFilter
  );

  const radio = snapshot.bluetooth_radio_state;
  const radioWarning =
    radio === "off" || radio === "disabled"
      ? "Windows'ta Bluetooth radyosu kapalı. Windows Ayarları'ndan Bluetooth'u etkinleştirip taramayı yenileyin."
      : radio === "missing"
      ? "Bu bilgisayarda Bluetooth adaptörü algılanmadı. USB klavyeler bulunmaya devam eder."
      : radio === "access_denied"
      ? "Windows, Bluetooth radyo durumuna erişimi reddetti. Gizlilik > Bluetooth izinlerini kontrol edin."
      : null;

  return (
    <>
      {radioWarning && (
        <div className="banner banner-warn">
          <span>
            <strong>Bluetooth Durumu ({radio}):</strong> {radioWarning}{" "}
            <a
              href={snapshot.bluetooth_settings_uri}
              className="link-inline"
              title="Windows Bluetooth Ayarları'nı Aç"
            >
              Windows Bluetooth Ayarları'nı Aç
            </a>
          </span>
        </div>
      )}

      {snapshot.discovery_errors.length > 0 && (
        <div className="banner banner-warn">
          <span>
            <strong>Kısmi Tarama Bildirimi:</strong>{" "}
            {snapshot.discovery_errors
              .map((e) => `${e.subsystem}: ${e.message}`)
              .join(" | ")}
          </span>
        </div>
      )}

      {snapshot.analysis_progress.active && (
        <div className="banner banner-info row-between">
          <span>
            <strong>{snapshot.analysis_progress.stage}:</strong>{" "}
            {snapshot.analysis_progress.message}
          </span>
          {snapshot.analysis_progress.cancellable && (
            <button type="button" className="btn btn-sm" onClick={onCancel}>
              İptal
            </button>
          )}
        </div>
      )}

      <div className="card">
        <div className="card-header">
          <div>
            <h2 className="card-title">Klavye veya Çevre Birimi Seçin</h2>
            <p className="card-desc">
              Yalnızca kullanıcının seçebileceği çevre birimleri gösteriliyor. Dahili Windows hub'ları, sistem sesi ve
              Bluetooth servis düğümleri varsayılan olarak gizlenir.
            </p>
          </div>
          <div className="row-actions">
            <button
              type="button"
              className="btn btn-primary"
              disabled={busy}
              onClick={() => onDiscover(true)}
            >
              {busy ? "Taranıyor..." : "Bluetooth ve USB Tara"}
            </button>
            <button
              type="button"
              className="btn"
              disabled={busy}
              onClick={() => onDiscover(false)}
            >
              Yalnızca Eşleşmişler
            </button>
          </div>
        </div>

        <div className="chip-row" style={{ marginTop: 10 }}>
          {CATEGORY_TABS.map((tab) => {
            const count =
              tab.id === "all"
                ? peripherals.length
                : peripherals.filter((d) => d.category === tab.id).length;
            const active = categoryFilter === tab.id;
            return (
              <button
                key={tab.id}
                type="button"
                className={`btn btn-sm ${active ? "btn-primary" : ""}`}
                onClick={() => setCategoryFilter(tab.id)}
              >
                {tab.label} ({count})
              </button>
            );
          })}
        </div>

        {filteredPeripherals.length === 0 ? (
          <div className="empty-state" style={{ marginTop: 14 }}>
            <p>
              Bu kategoride eşleşen çevre birimi bulunamadı. Bluetooth klavyenizi uyandırın, Windows Ayarları'nda
              eşleşmiş olduğundan emin olun (<code>ms-settings:bluetooth</code>) veya{" "}
              <strong>Tüm Çevre Birimleri</strong> sekmesine geçip <strong>Bluetooth ve USB Tara</strong> düğmesine tıklayın.
            </p>
          </div>
        ) : (
          <div className="device-grid">
            {filteredPeripherals.map((dev) => {
              const isSelected = snapshot.selected_device_id === dev.runtime_id;
              return (
                <div
                  key={dev.runtime_id}
                  className={`device-card ${isSelected ? "device-card-selected" : ""}`}
                >
                  <div className="row-between">
                    <div>
                      <strong className="device-name">{dev.display_label}</strong>
                      <div className="chip-row">
                        <span className="chip chip-transport">
                          {transportLabel(dev.transport)}
                        </span>
                        <span className="chip">{dev.pairing_state}</span>
                        {dev.connected === true && (
                          <span className="chip chip-ok">Bağlı</span>
                        )}
                        {dev.connected === false && (
                          <span className="chip chip-muted">Çevrimdışı / Uyku Modunda</span>
                        )}
                        {dev.is_keyboard_candidate && (
                          <span className="chip chip-accent">Klavye</span>
                        )}
                      </div>
                    </div>
                    <div className="row-actions">
                      <button
                        type="button"
                        className="btn btn-primary btn-sm"
                        disabled={busy}
                        onClick={() => onSelectAndAnalyze(dev.runtime_id, false)}
                      >
                        {isSelected ? "Yeniden Analiz Et" : "Seç ve Analiz Et"}
                      </button>
                    </div>
                  </div>

                  <div className="device-meta">
                    <span>VID:PID: {dev.vid_pid ?? "Yok"}</span>
                    <span>
                      {dev.manufacturer
                        ? `Üretici: ${dev.manufacturer}`
                        : dev.driver_provider
                        ? `Sürücü: ${dev.driver_provider}`
                        : "Üretici: Bilinmiyor"}
                    </span>
                    <span>Arayüzler: {dev.interfaces.join(", ") || "Yok"}</span>
                    {dev.battery_percent.value !== null ? (
                      <span className="row-actions">
                        Pil: {dev.battery_percent.value}%{" "}
                        <ProvenanceBadge provenance={dev.battery_percent.provenance} />
                      </span>
                    ) : (
                      <span>Pil: Pasif olarak okunamıyor</span>
                    )}
                  </div>

                  {dev.duplicate_model_group_size > 1 && (
                    <p className="warn-note">
                      Birden fazla aynı cihaz algılandı ({dev.duplicate_model_group_size}).
                      Hangi fiziksel cihaz olduğundan emin değilseniz, gelişmiş kontrollerin kilidini açmadan önce
                      diğer klavyeyi geçici olarak kapatın.
                    </p>
                  )}

                  {dev.pairing_state === "unpaired" && (
                    <p className="warn-note">
                      Windows'ta eşleştirilmemiş. Şurada eşleştirin:{" "}
                      <a href={snapshot.bluetooth_settings_uri} className="link-inline">
                        Windows Bluetooth Ayarları
                      </a>{" "}
                      ve yeniden tarayın.
                    </p>
                  )}
                </div>
              );
            })}
          </div>
        )}
      </div>

      {snapshot.saved_bindings.length > 0 && (
        <div className="card">
          <div className="card-header">
            <div>
              <h3 className="card-title">Hatırlanan Cihazlar</h3>
              <p className="card-desc">
                <code>%LOCALAPPDATA%/SystemCore</code> altında yerel olarak saklanır. Yazma izinleri
                başlatmalar arasında asla kalıcı hale getirilmez.
              </p>
            </div>
          </div>
          <div className="device-grid">
            {snapshot.saved_bindings.map((b) => (
              <div key={b.binding_id} className="device-card">
                <div className="row-between">
                  <div>
                    <strong>{b.display_label}</strong>
                    <div className="chip-row">
                      <span className="chip chip-transport">{transportLabel(b.transport)}</span>
                      {b.preferred_profile_id && (
                        <span className="chip">{b.preferred_profile_id}</span>
                      )}
                    </div>
                  </div>
                  <div className="row-actions">
                    <button
                      type="button"
                      className="btn btn-sm"
                      disabled={busy || !snapshot.selected_device_id}
                      onClick={onReconnect}
                    >
                      Yeniden Bağlan
                    </button>
                    <button
                      type="button"
                      className="btn btn-sm"
                      disabled={busy}
                      onClick={() => onForget(b.binding_id)}
                      title="Yalnızca yerel SystemCore bağlantısını kaldırır; Windows Bluetooth eşleşmesi korunur"
                    >
                      Unut
                    </button>
                  </div>
                </div>
              </div>
            ))}
          </div>
        </div>
      )}

      {internalDevices.length > 0 && (
        <div className="card">
          <div className="card-header">
            <div>
              <h3 className="card-title">Gelişmiş / Dahili Windows Cihazları</h3>
              <p className="card-desc">
                Dahili ses uçları, USB hub'ları ve Bluetooth servis düğümleri ana çevre birimi
                listesinden gizlenir.
              </p>
            </div>
            <button
              type="button"
              className="btn btn-sm"
              onClick={() => setShowInternal((v) => !v)}
            >
              {showInternal
                ? `Dahili Cihazları Gizle (${internalDevices.length})`
                : `Gelişmiş / Dahili Windows Cihazlarını Göster (${internalDevices.length})`}
            </button>
          </div>

          {showInternal && (
            <div className="cap-list" style={{ marginTop: 10 }}>
              {internalDevices.map((dev) => (
                <div key={dev.runtime_id} className="cap-row">
                  <div>
                    <strong>{dev.display_label}</strong>{" "}
                    <span className="chip">{dev.device_role}</span>{" "}
                    <span className="chip">{transportLabel(dev.transport)}</span>
                    <div className="card-desc">
                      VID:PID {dev.vid_pid ?? "Yok"} · Arayüzler:{" "}
                      {dev.interfaces.join(", ") || "Yok"}
                    </div>
                  </div>
                  <button
                    type="button"
                    className="btn btn-sm"
                    disabled={busy}
                    onClick={() => onSelectAndAnalyze(dev.runtime_id, false)}
                  >
                    İncele
                  </button>
                </div>
              ))}
            </div>
          )}
        </div>
      )}
    </>
  );
}
