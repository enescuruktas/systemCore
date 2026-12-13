import type { ActiveDeviceSession, PublicDeviceSummary } from "../../types/systemcore";

export function UniversalPowerPanel({session, device}: {
  session: ActiveDeviceSession;
  device?: PublicDeviceSummary;
}) {
  const bt = session.bluetooth_snapshot;
  const battery = bt?.battery_percent?.value != null ? bt.battery_percent : device?.battery_percent;
  const connected = bt?.connected ?? device?.connected;
  const notices = session.analysis.explanations.filter(line => /^(HID\+\+|F87 Pro Bluetooth|2\.4 GHz receiver)/.test(line));
  return <section className="card stack">
    <div className="row-between">
      <h2>Güç ve bağlantı</h2>
      <span className="badge">{connected == null ? "Durum bilinmiyor" : connected ? "Bağlı" : "Bağlantı yok"}</span>
    </div>
    <div className="row-wrap">
      <strong>{device?.display_label ?? session.transport}</strong>
      <span>{session.transport}</span>
      {bt && <span>{bt.paired}</span>}
    </div>
    <p>{battery?.value != null ? `Pil %${battery.value} · ${battery.provenance}` : "Pil seviyesi alınamadı."}</p>
    {battery?.note && <p className="muted">{battery.note}</p>}
    {battery?.observed_at_utc && <small>{new Date(battery.observed_at_utc).toLocaleString()}</small>}
    {notices.map(line => <p key={line} className="muted">{line}</p>)}
    {!session.receiver_settings && !session.hidpp_snapshot && <p className="muted">Bu bağlantıda doğrulanmış uyku veya kanal ayarı bulunamadı. Aygıtı uyandırıp yeniden analiz edebilirsiniz.</p>}
  </section>;
}
