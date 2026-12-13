import { useCallback, useEffect, useState } from "react";
import {
  Activity,
  Cpu,
  FolderKanban,
  Keyboard,
  Palette,
  Power,
  Settings,
  Terminal,
} from "lucide-react";
import {
  deleteProfile,
  executeCommand,
  exportDiagnosticsJson,
  exportProfile,
  formatIpcError,
  getKeyboardLayout,
  getSnapshot,
  importProfile,
  isTauriRuntime,
  listProfiles,
  refreshHardware,
  saveProfile,
  setActiveProfile,
  setReadOnlyMode,
  subscribeStateChanges,
} from "./api/client";
import { OverviewSection } from "./sections/OverviewSection";
import { LightingSection } from "./sections/LightingSection";
import { KeyConfigSection } from "./sections/KeyConfigSection";
import { MacrosSection } from "./sections/MacrosSection";
import { ProfilesSection } from "./sections/ProfilesSection";
import { PowerSection } from "./sections/PowerSection";
import { DiagnosticsSection } from "./sections/DiagnosticsSection";
import { SettingsSection } from "./sections/SettingsSection";
import type {
  AulaCommand,
  AulaProfile,
  AulaStateSnapshot,
  CommandOutcome,
  KeyPosition,
} from "./types/aula";

type SectionId =
  | "overview"
  | "lighting"
  | "keys"
  | "macros"
  | "profiles"
  | "power"
  | "diagnostics"
  | "settings";

const NAV_ITEMS: Array<{ id: SectionId; label: string; icon: typeof Cpu }> = [
  { id: "overview", label: "Device Overview", icon: Cpu },
  { id: "lighting", label: "Lighting", icon: Palette },
  { id: "keys", label: "Key Config", icon: Keyboard },
  { id: "macros", label: "Macros", icon: Terminal },
  { id: "profiles", label: "Profiles", icon: FolderKanban },
  { id: "power", label: "Power Management", icon: Power },
  { id: "diagnostics", label: "Diagnostics", icon: Activity },
  { id: "settings", label: "Settings", icon: Settings },
];

export function App() {
  const [section, setSection] = useState<SectionId>("overview");
  const [snapshot, setSnapshot] = useState<AulaStateSnapshot | null>(null);
  const [layout, setLayout] = useState<KeyPosition[]>([]);
  const [profiles, setProfiles] = useState<AulaProfile[]>([]);
  const [dryRun, setDryRun] = useState(false);
  const [busy, setBusy] = useState(false);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);
  const [lastOutcome, setLastOutcome] = useState<CommandOutcome | null>(null);

  const applySnapshot = useCallback((incoming: AulaStateSnapshot) => {
    // Responses and events can arrive out of order; never let an older revision replace a newer one.
    setSnapshot((prev) =>
      prev && incoming.revision < prev.revision ? prev : incoming
    );
  }, []);

  const loadStatic = useCallback(async () => {
    if (!isTauriRuntime()) {
      setErrorMsg(
        "Desktop preview opened outside Tauri runtime. Launch via `npm run tauri dev` inside apps/aula-desktop to connect to the Rust HID backend."
      );
      return;
    }
    setBusy(true);
    setErrorMsg(null);
    try {
      // The backend resolves discovery + identity verification on its own; get_snapshot waits for
      // the first pass, so no manual verification step is needed here.
      const [snap, keys, savedProfiles] = await Promise.all([
        getSnapshot(),
        getKeyboardLayout(),
        listProfiles(),
      ]);
      applySnapshot(snap);
      setLayout(keys);
      setProfiles(savedProfiles);
    } catch (err) {
      setErrorMsg(formatIpcError(err));
    } finally {
      setBusy(false);
    }
  }, [applySnapshot]);

  useEffect(() => {
    let cancelled = false;
    let unlisten: (() => void) | undefined;
    // Subscribe before the initial fetch so no backend state change can be missed.
    void subscribeStateChanges((snap) => {
      if (!cancelled) applySnapshot(snap);
    }).then((fn) => {
      if (cancelled) fn();
      else unlisten = fn;
    });
    void loadStatic();
    return () => {
      cancelled = true;
      if (unlisten) unlisten();
    };
  }, [applySnapshot, loadStatic]);

  const handleRefresh = async () => {
    setBusy(true);
    setErrorMsg(null);
    try {
      const snap = await refreshHardware();
      applySnapshot(snap);
    } catch (err) {
      setErrorMsg(formatIpcError(err));
    } finally {
      setBusy(false);
    }
  };

  const handleUpdateDraft = (updater: (prev: AulaProfile) => AulaProfile) => {
    if (!snapshot) return;
    const nextProfile = updater(snapshot.active_profile);
    setSnapshot((prev) => (prev ? { ...prev, active_profile: nextProfile } : prev));
    if (isTauriRuntime()) {
      void setActiveProfile(nextProfile).catch((err) =>
        setErrorMsg(formatIpcError(err))
      );
    }
  };

  const handleRunCommand = async (
    command: AulaCommand,
    confirmPersistent: boolean
  ) => {
    setBusy(true);
    setErrorMsg(null);
    try {
      const outcome = await executeCommand({
        command,
        dry_run: dryRun,
        confirm_persistent_write: confirmPersistent,
      });
      setLastOutcome(outcome);
      const updated = await getSnapshot();
      applySnapshot(updated);
    } catch (err) {
      setErrorMsg(formatIpcError(err));
    } finally {
      setBusy(false);
    }
  };

  const handleToggleReadOnly = async (readOnly: boolean) => {
    setBusy(true);
    setErrorMsg(null);
    try {
      const snap = await setReadOnlyMode(readOnly);
      applySnapshot(snap);
    } catch (err) {
      setErrorMsg(formatIpcError(err));
    } finally {
      setBusy(false);
    }
  };

  const handleSaveProfile = async (profile: AulaProfile) => {
    setBusy(true);
    setErrorMsg(null);
    try {
      await saveProfile(profile);
      const [snap, list] = await Promise.all([getSnapshot(), listProfiles()]);
      applySnapshot(snap);
      setProfiles(list);
    } catch (err) {
      setErrorMsg(formatIpcError(err));
    } finally {
      setBusy(false);
    }
  };

  const handleSelectProfile = async (profile: AulaProfile) => {
    setBusy(true);
    setErrorMsg(null);
    try {
      const snap = await setActiveProfile(profile);
      applySnapshot(snap);
    } catch (err) {
      setErrorMsg(formatIpcError(err));
    } finally {
      setBusy(false);
    }
  };

  const handleDeleteProfile = async (id: string) => {
    setBusy(true);
    setErrorMsg(null);
    try {
      await deleteProfile(id);
      setProfiles(await listProfiles());
    } catch (err) {
      setErrorMsg(formatIpcError(err));
    } finally {
      setBusy(false);
    }
  };

  const handleImportProfile = async (jsonText: string) => {
    setBusy(true);
    setErrorMsg(null);
    try {
      await importProfile(jsonText);
      const [snap, list] = await Promise.all([getSnapshot(), listProfiles()]);
      applySnapshot(snap);
      setProfiles(list);
    } catch (err) {
      setErrorMsg(formatIpcError(err));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="app-shell">
      <aside className="sidebar" aria-label="Primary Navigation">
        <div className="brand-block">
          <h1 className="brand-title">SystemCore AULA</h1>
          <p className="brand-subtitle">F87 / F87 Pro Hardware Suite</p>
        </div>

        <nav className="nav-list">
          {NAV_ITEMS.map((item) => {
            const Icon = item.icon;
            return (
              <button
                key={item.id}
                type="button"
                className={`nav-item ${section === item.id ? "active" : ""}`}
                onClick={() => setSection(item.id)}
              >
                <Icon size={16} />
                <span>{item.label}</span>
              </button>
            );
          })}
        </nav>

        <div className="sidebar-footer">
          <div>
            Safety:{" "}
            <strong>
              {snapshot?.read_only_mode ?? true ? "Read-Only" : "Write Armed"}
            </strong>
          </div>
          <div>
            Mode: <strong>{snapshot?.overview.connection_mode ?? "offline"}</strong>
          </div>
        </div>
      </aside>

      <div className="main-area">
        <header className="topbar">
          <div className="topbar-meta">
            <strong>
              {snapshot?.overview.product ?? "AULA F87 / F87 Pro Controller"}
            </strong>
            <span className="badge badge-info">
              {snapshot?.overview.vid_pid ?? "No device"}
            </span>
            {snapshot?.overview.identity_status.kind === "verified" && (
              <span className="badge badge-ok">
                Identity Verified (0x82)
              </span>
            )}
            {snapshot?.read_only_mode && (
              <span className="badge badge-ok">Read-Only Lock Active</span>
            )}
            {dryRun && <span className="badge badge-warn">Dry-Run Enabled</span>}
          </div>

          <div className="topbar-actions">
            <button
              type="button"
              className="btn"
              onClick={() => handleToggleReadOnly(!(snapshot?.read_only_mode ?? true))}
              disabled={busy || !snapshot}
              title="Explicit session write lock. Persistent writes still require per-action confirmation, backup and readback."
            >
              {snapshot?.read_only_mode ?? true
                ? "Unlock Writes"
                : "Lock (Read-Only)"}
            </button>
            <button
              type="button"
              className="btn"
              onClick={handleRefresh}
              disabled={busy || !isTauriRuntime()}
            >
              {busy ? "Working..." : "Scan Hardware"}
            </button>
          </div>
        </header>

        <main className="content">
          {errorMsg && (
            <div className="banner banner-danger" role="alert">
              <span>{errorMsg}</span>
            </div>
          )}

          {lastOutcome && (
            <div className="banner banner-info">
              <div>
                <strong>{lastOutcome.message}</strong>
                {lastOutcome.planned_transfers.length > 0 && (
                  <div className="mono" style={{ marginTop: 6 }}>
                    {lastOutcome.planned_transfers.map((t, idx) =>
                      t.kind === "set_feature"
                        ? `#${idx + 1} SET_FEATURE ${t.collection_tag} ID=0x${t.report_id
                            .toString(16)
                            .padStart(2, "0")} (${t.length}B) [${t.preview_hex}]`
                        : `#${idx + 1} GET_FEATURE ${t.collection_tag} ID=0x${t.report_id
                            .toString(16)
                            .padStart(2, "0")} (${t.length}B)`
                    ).join(" | ")}
                  </div>
                )}
              </div>
            </div>
          )}

          {!snapshot ? (
            <div className="card">
              <h2 className="card-title">Detecting keyboard…</h2>
              <p className="card-desc">
                Hardware discovery and read-only identity verification run automatically. No
                fabricated device state is displayed while the Rust backend is unavailable.
              </p>
            </div>
          ) : (
            <>
              {!snapshot.initialized && (
                <div className="banner banner-info">
                  <span>Hardware discovery is still running…</span>
                </div>
              )}
              {section === "overview" && (
                <OverviewSection
                  snapshot={snapshot}
                  onRefresh={handleRefresh}
                  onRunCommand={handleRunCommand}
                  busy={busy}
                />
              )}
              {section === "lighting" && (
                <LightingSection
                  snapshot={snapshot}
                  layout={layout}
                  dryRun={dryRun}
                  onUpdateDraft={handleUpdateDraft}
                  onRunCommand={handleRunCommand}
                  busy={busy}
                />
              )}
              {section === "keys" && (
                <KeyConfigSection
                  snapshot={snapshot}
                  layout={layout}
                  dryRun={dryRun}
                  onUpdateDraft={handleUpdateDraft}
                  onRunCommand={handleRunCommand}
                  busy={busy}
                />
              )}
              {section === "macros" && (
                <MacrosSection
                  snapshot={snapshot}
                  dryRun={dryRun}
                  onUpdateDraft={handleUpdateDraft}
                  onRunCommand={handleRunCommand}
                  busy={busy}
                />
              )}
              {section === "profiles" && (
                <ProfilesSection
                  snapshot={snapshot}
                  profiles={profiles}
                  dryRun={dryRun}
                  onSaveProfile={handleSaveProfile}
                  onSelectProfile={handleSelectProfile}
                  onDeleteProfile={handleDeleteProfile}
                  onExportProfile={exportProfile}
                  onImportProfile={handleImportProfile}
                  onRunCommand={handleRunCommand}
                  busy={busy}
                />
              )}
              {section === "power" && (
                <PowerSection
                  snapshot={snapshot}
                  dryRun={dryRun}
                  onUpdateDraft={handleUpdateDraft}
                  onRunCommand={handleRunCommand}
                  busy={busy}
                />
              )}
              {section === "diagnostics" && (
                <DiagnosticsSection
                  snapshot={snapshot}
                  onExportDiagnostics={exportDiagnosticsJson}
                  busy={busy}
                />
              )}
              {section === "settings" && (
                <SettingsSection
                  snapshot={snapshot}
                  dryRun={dryRun}
                  onToggleDryRun={setDryRun}
                  onToggleReadOnly={handleToggleReadOnly}
                  busy={busy}
                />
              )}
            </>
          )}
        </main>
      </div>
    </div>
  );
}

export default App;
