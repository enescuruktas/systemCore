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
  { id: "keyboard", label: "Keyboards" },
  { id: "mouse", label: "Mice" },
  { id: "headset", label: "Headsets" },
  { id: "all", label: "All Peripherals" },
];

function transportLabel(t: PublicDeviceSummary["transport"]): string {
  switch (t) {
    case "usb":
      return "USB Wired";
    case "receiver":
      return "2.4 GHz Receiver";
    case "bluetooth_classic":
      return "Bluetooth Classic";
    case "bluetooth_le":
      return "Bluetooth LE";
    default:
      return "Unknown";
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
      ? "Bluetooth radio is turned off in Windows. Enable Bluetooth in Windows Settings and refresh discovery."
      : radio === "missing"
      ? "No Bluetooth adapter detected on this PC. USB keyboards remain discoverable."
      : radio === "access_denied"
      ? "Windows denied access to Bluetooth radio status. Check Privacy > Bluetooth permissions."
      : null;

  return (
    <>
      {radioWarning && (
        <div className="banner banner-warn">
          <span>
            <strong>Bluetooth Status ({radio}):</strong> {radioWarning}{" "}
            <a
              href={snapshot.bluetooth_settings_uri}
              className="link-inline"
              title="Open Windows Bluetooth Settings"
            >
              Open Windows Bluetooth Settings
            </a>
          </span>
        </div>
      )}

      {snapshot.discovery_errors.length > 0 && (
        <div className="banner banner-warn">
          <span>
            <strong>Partial Discovery Notice:</strong>{" "}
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
              Cancel
            </button>
          )}
        </div>
      )}

      <div className="card">
        <div className="card-header">
          <div>
            <h2 className="card-title">Select a Keyboard or Peripheral</h2>
            <p className="card-desc">
              Showing user-selectable peripherals only. Internal Windows hubs, system audio, and
              Bluetooth service nodes are hidden by default.
            </p>
          </div>
          <div className="row-actions">
            <button
              type="button"
              className="btn btn-primary"
              disabled={busy}
              onClick={() => onDiscover(true)}
            >
              {busy ? "Scanning..." : "Scan Bluetooth & USB"}
            </button>
            <button
              type="button"
              className="btn"
              disabled={busy}
              onClick={() => onDiscover(false)}
            >
              Paired Only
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
              No matching peripherals found in this category. Wake your Bluetooth keyboard, ensure
              it is paired in Windows Settings (<code>ms-settings:bluetooth</code>), or switch to{" "}
              <strong>All Peripherals</strong> and click <strong>Scan Bluetooth & USB</strong>.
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
                          <span className="chip chip-ok">Connected</span>
                        )}
                        {dev.connected === false && (
                          <span className="chip chip-muted">Offline / Sleeping</span>
                        )}
                        {dev.is_keyboard_candidate && (
                          <span className="chip chip-accent">Keyboard</span>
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
                        {isSelected ? "Re-Analyze" : "Select & Analyze"}
                      </button>
                    </div>
                  </div>

                  <div className="device-meta">
                    <span>VID:PID: {dev.vid_pid ?? "N/A"}</span>
                    <span>
                      {dev.manufacturer
                        ? `Manufacturer: ${dev.manufacturer}`
                        : dev.driver_provider
                        ? `Driver: ${dev.driver_provider}`
                        : "Manufacturer: Unknown"}
                    </span>
                    <span>Interfaces: {dev.interfaces.join(", ") || "None"}</span>
                    {dev.battery_percent.value !== null ? (
                      <span className="row-actions">
                        Battery: {dev.battery_percent.value}%{" "}
                        <ProvenanceBadge provenance={dev.battery_percent.provenance} />
                      </span>
                    ) : (
                      <span>Battery: Not exposed passively</span>
                    )}
                  </div>

                  {dev.duplicate_model_group_size > 1 && (
                    <p className="warn-note">
                      Multiple identical devices detected ({dev.duplicate_model_group_size}).
                      If unsure which physical unit this is, temporarily power off the other
                      keyboard before unlocking advanced controls.
                    </p>
                  )}

                  {dev.pairing_state === "unpaired" && (
                    <p className="warn-note">
                      Unpaired in Windows. Pair in{" "}
                      <a href={snapshot.bluetooth_settings_uri} className="link-inline">
                        Windows Bluetooth Settings
                      </a>{" "}
                      and re-scan.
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
              <h3 className="card-title">Remembered Devices</h3>
              <p className="card-desc">
                Saved locally in <code>%LOCALAPPDATA%/SystemCore</code>. Write permissions are
                never persisted across launches.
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
                      Reconnect
                    </button>
                    <button
                      type="button"
                      className="btn btn-sm"
                      disabled={busy}
                      onClick={() => onForget(b.binding_id)}
                      title="Removes local SystemCore binding only; keeps Windows Bluetooth pairing"
                    >
                      Forget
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
              <h3 className="card-title">Advanced / Internal Windows Devices</h3>
              <p className="card-desc">
                Internal audio endpoints, USB hubs, and Bluetooth service nodes hidden from the
                main peripheral list.
              </p>
            </div>
            <button
              type="button"
              className="btn btn-sm"
              onClick={() => setShowInternal((v) => !v)}
            >
              {showInternal
                ? `Hide Internal Devices (${internalDevices.length})`
                : `Show Advanced / Internal Windows Devices (${internalDevices.length})`}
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
                      VID:PID {dev.vid_pid ?? "N/A"} · Interfaces:{" "}
                      {dev.interfaces.join(", ") || "None"}
                    </div>
                  </div>
                  <button
                    type="button"
                    className="btn btn-sm"
                    disabled={busy}
                    onClick={() => onSelectAndAnalyze(dev.runtime_id, false)}
                  >
                    Inspect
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
