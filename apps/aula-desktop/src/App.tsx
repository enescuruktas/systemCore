import { useCallback, useEffect, useRef, useState } from "react";
import { ReceiverPanel } from "./features/power/ReceiverPanel";
import { UniversalPowerPanel } from "./features/power/UniversalPowerPanel";
import {
  Activity,
  Bluetooth,
  Cpu,
  FolderKanban,
  Keyboard,
  MousePointer,
  Palette,
  Power,
  Settings,
  Terminal,
  Volume2,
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
import {
  appAnalyzeSelected,
  appApproveLegacyMigration,
  appCancelOperation,
  appDeleteLocalProfile,
  appDiscoverDevices,
  appExecuteAction,
  appExportSanitizedDiagnostics,
  appForgetDevice,
  appGetSnapshot,
  appImportLocalProfile,
  appListLocalProfiles,
  appPlanAction,
  appReconnectSelected,
  appSelectDevice,
  appSetReadOnly,
  formatAppError,
  subscribeSystemCoreState, subscribePowerShortcut,
} from "./api/systemcore";
import { AudioControlPanel } from "./features/audio/AudioControlPanel";
import { DeviceSelectionView } from "./features/devices/DeviceSelectionView";
import { LogitechControlPanel } from "./features/hidpp/LogitechControlPanel";
import { UniversalLightingPanel } from "./features/lighting/UniversalLightingPanel";
import { UniversalKeyboardView } from "./features/keyboard/UniversalKeyboardView";
import { LocalProfilesPanel } from "./features/profiles/LocalProfilesPanel";
import { SanitizedDiagnosticsPanel } from "./features/diagnostics/SanitizedDiagnosticsPanel";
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
import type {
  AppSnapshot,
  HardwareActionPlan,
  HardwareActionRequest,
  ProtocolProfile,
} from "./types/systemcore";
import {
  type AppSectionId,
  isStaleAppSnapshot,
  visibleSectionsForSession,
} from "./utils/capabilityGate";

const NAV_ITEMS: Array<{ id: AppSectionId; label: string; icon: typeof Cpu }> = [
  { id: "devices", label: "Cihazlar", icon: Bluetooth },
  { id: "overview", label: "Cihaz Özeti", icon: Cpu },
  { id: "lighting", label: "Aydınlatma", icon: Palette },
  { id: "keys", label: "Tuş Ayarları", icon: Keyboard },
  { id: "macros", label: "Makrolar", icon: Terminal },
  { id: "mouse", label: "Fare ve DPI", icon: MousePointer },
  { id: "audio", label: "Ses ve Mikrofon", icon: Volume2 },
  { id: "profiles", label: "Profiller", icon: FolderKanban },
  { id: "power", label: "Güç ve Ana Bilgisayarlar", icon: Power },
  { id: "diagnostics", label: "Tanılama", icon: Activity },
  { id: "settings", label: "Ayarlar", icon: Settings },
];

export function App() {
  const [section, setSection] = useState<AppSectionId>("devices");
  const [appSnapshot, setAppSnapshot] = useState<AppSnapshot | null>(null);
  const [localProfiles, setLocalProfiles] = useState<ProtocolProfile[]>([]);
  const [snapshot, setSnapshot] = useState<AulaStateSnapshot | null>(null);
  const [layout, setLayout] = useState<KeyPosition[]>([]);
  const [profiles, setProfiles] = useState<AulaProfile[]>([]);
  const [dryRun, setDryRun] = useState(false);
  const [busy, setBusy] = useState(false);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);
  const [lastOutcome, setLastOutcome] = useState<CommandOutcome | null>(null);
  const [universalMsg, setUniversalMsg] = useState<string | null>(null);

  const latest = useRef<AppSnapshot | null>(null);
  const applyAppSnapshot = useCallback((incoming: AppSnapshot) => {
    if (isStaleAppSnapshot(latest.current, incoming)) return;
    const sameTarget = latest.current?.session_generation === incoming.session_generation;
    latest.current = incoming;
    setAppSnapshot(incoming);
    const aulaSnap = incoming.active_session?.aula_snapshot ?? null;
    if (aulaSnap) {
      setSnapshot((prev) =>
        sameTarget && prev && aulaSnap.revision < prev.revision ? prev : aulaSnap
      );
    } else {
      setSnapshot(null);
    }
  }, []);

  const applyAulaSnapshot = useCallback((incoming: AulaStateSnapshot) => {
    if (!latest.current?.active_session?.aula_snapshot) return;
    setSnapshot((prev) =>
      prev && incoming.revision < prev.revision ? prev : incoming
    );
  }, []);

  const loadInitial = useCallback(async () => {
    if (!isTauriRuntime()) {
      setErrorMsg(
        "Masaüstü önizlemesi Tauri çalışma zamanı dışında açıldı. Rust arka ucuna bağlanmak için apps/aula-desktop içinde `npm run tauri dev` komutunu çalıştırın."
      );
      return;
    }
    setBusy(true);
    setErrorMsg(null);
    try {
      const [appSnap, locProfiles, keys, savedProfiles] = await Promise.all([
        appGetSnapshot(),
        appListLocalProfiles(),
        getKeyboardLayout(),
        listProfiles(),
      ]);
      applyAppSnapshot(appSnap);
      setLocalProfiles(locProfiles);
      setLayout(keys);
      setProfiles(savedProfiles);
      const discovered = await appDiscoverDevices(true);
      applyAppSnapshot(discovered);
    } catch (err) {
      setErrorMsg(formatAppError(err));
    } finally {
      setBusy(false);
    }
  }, [applyAppSnapshot]);

  useEffect(() => {
    let cancelled = false;
    let unlistenApp: (() => void) | undefined;
    let unlistenAula: (() => void) | undefined;
    let unlistenShortcut: (() => void) | undefined;
    void subscribePowerShortcut(() => {
      if (!cancelled && latest.current?.active_session?.hidpp_snapshot?.active_shortcut != null) setSection("power");
    }).then(fn => { if (cancelled) fn(); else unlistenShortcut = fn; });
    void subscribeSystemCoreState((snap) => {
      if (!cancelled) applyAppSnapshot(snap);
    }).then((fn) => {
      if (cancelled) fn();
      else unlistenApp = fn;
    });

    void subscribeStateChanges((snap) => {
      if (!cancelled) applyAulaSnapshot(snap);
    }).then((fn) => {
      if (cancelled) fn();
      else unlistenAula = fn;
    });

    void loadInitial();

    return () => {
      cancelled = true;
      if (unlistenApp) unlistenApp();
      unlistenShortcut?.();
      if (unlistenAula) unlistenAula();
    };
  }, [applyAppSnapshot, applyAulaSnapshot, loadInitial]);

  const activeSession = appSnapshot?.active_session ?? null;
  const visibleSections = visibleSectionsForSession(activeSession);

  useEffect(() => {
    if (!visibleSections.includes(section)) {
      setSection("devices");
    }
  }, [section, visibleSections]);

  const handleDiscover = async (includeUnpaired: boolean) => {
    setBusy(true);
    setErrorMsg(null);
    try {
      const snap = await appDiscoverDevices(includeUnpaired);
      applyAppSnapshot(snap);
    } catch (err) {
      setErrorMsg(formatAppError(err));
    } finally {
      setBusy(false);
    }
  };

  const handleSelectAndAnalyze = async (runtimeId: string, allowUncached: boolean) => {
    setBusy(true);
    setErrorMsg(null);
    try {
      applyAppSnapshot(await appSelectDevice(runtimeId));
      const analyzed = await appAnalyzeSelected(allowUncached);
      applyAppSnapshot(analyzed);
      setLocalProfiles(await appListLocalProfiles());
      setSection("overview");
    } catch (err) {
      setErrorMsg(formatAppError(err));
    } finally {
      setBusy(false);
    }
  };

  const handleDeepInspect = async () => {
    setBusy(true);
    setErrorMsg(null);
    try {
      const analyzed = await appAnalyzeSelected(true);
      applyAppSnapshot(analyzed);
      setLocalProfiles(await appListLocalProfiles());
    } catch (err) {
      setErrorMsg(formatAppError(err));
    } finally {
      setBusy(false);
    }
  };

  const handleReconnect = async () => {
    setBusy(true);
    setErrorMsg(null);
    try {
      const snap = await appReconnectSelected();
      applyAppSnapshot(snap);
    } catch (err) {
      setErrorMsg(formatAppError(err));
    } finally {
      setBusy(false);
    }
  };

  const handleForget = async (bindingId: string) => {
    setBusy(true);
    setErrorMsg(null);
    try {
      const snap = await appForgetDevice(bindingId);
      applyAppSnapshot(snap);
    } catch (err) {
      setErrorMsg(formatAppError(err));
    } finally {
      setBusy(false);
    }
  };

  const handleToggleAppReadOnly = async (readOnly: boolean) => {
    setBusy(true);
    setErrorMsg(null);
    try {
      const snap = await appSetReadOnly(readOnly, appSnapshot?.session_generation);
      applyAppSnapshot(snap);
    } catch (err) {
      setErrorMsg(formatAppError(err));
      await appGetSnapshot().then(applyAppSnapshot).catch(() => {});
    } finally {
      setBusy(false);
    }
  };

  const handleRefreshAula = async () => {
    setBusy(true);
    setErrorMsg(null);
    try {
      const snap = await refreshHardware();
      applyAulaSnapshot(snap);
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
      const outcome = await executeCommand(
        {
          command,
          dry_run: dryRun,
          confirm_persistent_write: confirmPersistent,
        },
        appSnapshot?.session_generation
      );
      setLastOutcome(outcome);
      const updated = await getSnapshot();
      applyAulaSnapshot(updated);
    } catch (err) {
      setErrorMsg(formatIpcError(err));
    } finally {
      setBusy(false);
    }
  };

  const handleToggleAulaReadOnly = async (readOnly: boolean) => {
    setBusy(true);
    setErrorMsg(null);
    try {
      const snap = await setReadOnlyMode(readOnly, appSnapshot?.session_generation);
      applyAulaSnapshot(snap);
      const appSnap = await appGetSnapshot();
      applyAppSnapshot(appSnap);
    } catch (err) {
      setErrorMsg(formatIpcError(err));
    } finally {
      setBusy(false);
    }
  };

  const handleExecuteUniversalAction = async (req: HardwareActionRequest) => {
    if (!appSnapshot?.active_session) return;
    setBusy(true);
    setErrorMsg(null);
    setUniversalMsg(null);
    try {
      const [outcome, updatedSnap] = await appExecuteAction(
        appSnapshot.active_session.runtime_id,
        appSnapshot.session_generation,
        appSnapshot.revision,
        req,
        dryRun,
        null
      );
      applyAppSnapshot(updatedSnap);
      setUniversalMsg(outcome.message);
    } catch (err) {
      setErrorMsg(formatAppError(err));
      if (req.kind.startsWith("hidpp_")) await appGetSnapshot().then(applyAppSnapshot).catch(() => {});
    } finally {
      setBusy(false);
    }
  };

  const handlePlanPersistent = async (
    req: HardwareActionRequest
  ): Promise<HardwareActionPlan | null> => {
    if (!appSnapshot?.active_session) return null;
    setBusy(true);
    setErrorMsg(null);
    try {
      return await appPlanAction(
        appSnapshot.active_session.runtime_id,
        appSnapshot.session_generation,
        req
      );
    } catch (err) {
      setErrorMsg(formatAppError(err));
      return null;
    } finally {
      setBusy(false);
    }
  };

  const handleConfirmUniversalPlan = async (
    plan: HardwareActionPlan,
    req: HardwareActionRequest
  ) => {
    setBusy(true);
    setErrorMsg(null);
    setUniversalMsg(null);
    try {
      const [outcome, updatedSnap] = await appExecuteAction(
        plan.target_id,
        plan.generation,
        plan.expected_revision,
        req,
        dryRun,
        plan.approval_token ?? null
      );
      applyAppSnapshot(updatedSnap);
      setUniversalMsg(outcome.message);
    } catch (err) {
      setErrorMsg(formatAppError(err));
      if (req.kind.startsWith("hidpp_")) await appGetSnapshot().then(applyAppSnapshot).catch(() => {});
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
      applyAulaSnapshot(snap);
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
      applyAulaSnapshot(snap);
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
      applyAulaSnapshot(snap);
      setProfiles(list);
    } catch (err) {
      setErrorMsg(formatIpcError(err));
    } finally {
      setBusy(false);
    }
  };

  const activeDeviceLabel =
    appSnapshot?.discovered_devices.find((d) => d.runtime_id === activeSession?.runtime_id)
      ?.display_label ?? "Cihaz seçilmedi";

  return (
    <div className="app-shell">
      <aside className="sidebar" aria-label="Ana gezinme">
        <div className="brand-block">
          <h1 className="brand-title">SystemCore</h1>
          <p className="brand-subtitle">Donanım ve Bluetooth Platformu</p>
        </div>

        <nav className="nav-list">
          {NAV_ITEMS.filter((item) => visibleSections.includes(item.id)).map((item) => {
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
            Güvenlik:{" "}
            <strong>
              {activeSession?.read_only_mode ?? true ? "Salt Okunur" : "Yazma Açık"}
            </strong>
          </div>
          <div>
            Aktarım: <strong>{activeSession?.transport ?? "yok"}</strong>
          </div>
        </div>
      </aside>

      <div className="main-area">
        <header className="topbar">
          <div className="topbar-meta">
            <strong>{activeDeviceLabel}</strong>
            <span className="badge badge-info">
              {activeSession?.transport ?? "boşta"}
            </span>
            {activeSession?.read_only_mode !== false && (
              <span className="badge badge-ok">Salt Okunur Kilit Etkin</span>
            )}
            {dryRun && <span className="badge badge-warn">Dry-Run Etkin</span>}
          </div>

          <div className="topbar-actions">
            {activeSession && (
              <button
                type="button"
                className="btn"
                onClick={() => void handleToggleAppReadOnly(!activeSession.read_only_mode)}
                disabled={
                  busy ||
                  (!activeSession.aula_snapshot &&
                  !activeSession.hidpp_snapshot && !activeSession.receiver_settings &&
                    !activeSession.lamp_array &&
                    !(activeSession.audio_endpoints && activeSession.audio_endpoints.length > 0))
                }
                title="Yazma kilidi yalnızca doğrulanmış yetenekler için açılabilir."
              >
                {activeSession.hidpp_snapshot?.active_shortcut != null ? "Kısayolu geri yükle ve kilitle" : activeSession.read_only_mode ? "Yazmayı Aç" : "Kilitle (Salt Okunur)"}
              </button>
            )}
            <button
              type="button"
              className="btn"
              onClick={() => void handleDiscover(true)}
              disabled={busy || !isTauriRuntime()}
            >
              {busy ? "Taranıyor..." : "Donanımı Tara"}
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
              </div>
            </div>
          )}

          {universalMsg && (
            <div className="banner banner-info">
              <div>
                <strong>{universalMsg}</strong>
              </div>
            </div>
          )}

          {section === "devices" && appSnapshot && (
            <DeviceSelectionView
              snapshot={appSnapshot}
              busy={busy}
              onDiscover={(inc) => void handleDiscover(inc)}
              onSelectAndAnalyze={(id, uncached) => void handleSelectAndAnalyze(id, uncached)}
              onReconnect={() => void handleReconnect()}
              onForget={(id) => void handleForget(id)}
              onCancel={() => void appCancelOperation()}
            />
          )}

          {section === "overview" && activeSession && appSnapshot && (
            <>
          {activeSession.hidpp_status && (
            <div className="card stack">
              <strong>Logitech HID++ · {activeSession.hidpp_status}</strong>
              {!activeSession.hidpp_snapshot && <p>{activeSession.analysis.explanations.filter(line => line.startsWith("HID++")).slice(-1)[0] ?? "Klavyeyi uyandırıp yeniden bağlayın."}</p>}
              <div className="row-wrap">
                {visibleSections.includes("keys") && <button className="btn" onClick={() => setSection("keys")}>Tuş ayarları</button>}
                {visibleSections.includes("power") && <button className="btn" onClick={() => setSection("power")}>Güç ve kanallar</button>}
                {!activeSession.hidpp_snapshot && <>
                  <button className="btn" disabled={busy} onClick={() => void handleReconnect()}>Yeniden bağlan</button>
                  <button className="btn" onClick={() => setSection("diagnostics")}>Gizliliği koruyan tanılama</button>
                </>}
              </div>
            </div>
          )}
          <UniversalKeyboardView
                snapshot={appSnapshot}
                session={activeSession}
                busy={busy}
                onSwitchDevice={() => setSection("devices")}
                onAnalyzeUncached={() => void handleDeepInspect()}
                onReconnect={() => void handleReconnect()}
                onForgetActive={(id) => void handleForget(id)}
              />
              {snapshot && (
                <OverviewSection
                  snapshot={snapshot}
                  onRefresh={() => void handleRefreshAula()}
                  onRunCommand={(cmd, c) => void handleRunCommand(cmd, c)}
                  busy={busy}
                />
              )}
            </>
          )}

          {section === "lighting" && (
            <>
          {activeSession?.receiver_settings && (
            <ReceiverPanel key={activeSession.runtime_id + activeSession.receiver_settings.digest + String(activeSession.read_only_mode)}
              mode="lighting" settings={activeSession.receiver_settings} busy={busy}
              locked={activeSession.read_only_mode} plan={handlePlanPersistent} confirm={handleConfirmUniversalPlan} />
          )}
          {activeSession?.lamp_array && (
                <UniversalLightingPanel
                  lampArray={activeSession.lamp_array}
                  readOnlyMode={activeSession.read_only_mode}
                  busy={busy}
                  onExecute={handleExecuteUniversalAction}
                />
              )}
              {snapshot && (
                <LightingSection
                  snapshot={snapshot}
                  layout={layout}
                  dryRun={dryRun}
                  onUpdateDraft={handleUpdateDraft}
                  onRunCommand={(cmd, c) => void handleRunCommand(cmd, c)}
                  busy={busy}
                />
              )}
            </>
          )}

          {section === "keys" && (
            <>
              {activeSession?.hidpp_snapshot && (
            <LogitechControlPanel key={activeSession.runtime_id + ":" + activeSession.session_generation + ":" + activeSession.hidpp_snapshot.device_index + ":" + String(activeSession.read_only_mode)}
                  hidpp={activeSession.hidpp_snapshot}
                  readOnlyMode={activeSession.read_only_mode}
                  busy={busy}
                  mode="keys"
                  onExecute={handleExecuteUniversalAction}
                  onPlanPersistent={handlePlanPersistent}
                  onConfirmPlan={handleConfirmUniversalPlan}
                />
              )}
              {snapshot && (
                <KeyConfigSection
                  snapshot={snapshot}
                  layout={layout}
                  dryRun={dryRun}
                  onUpdateDraft={handleUpdateDraft}
                  onRunCommand={(cmd, c) => void handleRunCommand(cmd, c)}
                  busy={busy}
                />
              )}
            </>
          )}

          {section === "mouse" && activeSession?.hidpp_snapshot && (
            <LogitechControlPanel key={activeSession.runtime_id + ":" + activeSession.session_generation + ":" + activeSession.hidpp_snapshot.device_index + ":" + String(activeSession.read_only_mode)}
              hidpp={activeSession.hidpp_snapshot}
              readOnlyMode={activeSession.read_only_mode}
              busy={busy}
              mode="mouse"
              onExecute={handleExecuteUniversalAction}
              onPlanPersistent={handlePlanPersistent}
              onConfirmPlan={handleConfirmUniversalPlan}
            />
          )}

          {section === "audio" && activeSession && (
            <AudioControlPanel
              endpoints={activeSession.audio_endpoints ?? []}
              readOnlyMode={activeSession.read_only_mode}
              busy={busy}
              onExecute={handleExecuteUniversalAction}
            />
          )}

          {section === "macros" && snapshot && (
            <MacrosSection
              snapshot={snapshot}
              dryRun={dryRun}
              onUpdateDraft={handleUpdateDraft}
              onRunCommand={(cmd, c) => void handleRunCommand(cmd, c)}
              busy={busy}
            />
          )}

          {section === "profiles" && (
            <>
              {appSnapshot && (
                <LocalProfilesPanel
                  profiles={localProfiles}
                  migration={appSnapshot.legacy_migration}
                  busy={busy}
                  onImportProfile={(raw) => {
                    void appImportLocalProfile(raw)
                      .then(() => appListLocalProfiles().then(setLocalProfiles))
                      .catch((e) => setErrorMsg(formatAppError(e)));
                  }}
                  onDeleteProfile={(id) => {
                    void appDeleteLocalProfile(id)
                      .then(() => appListLocalProfiles().then(setLocalProfiles))
                      .catch((e) => setErrorMsg(formatAppError(e)));
                  }}
                  onApproveMigration={() => {
                    void appApproveLegacyMigration()
                      .then(() => appGetSnapshot().then(applyAppSnapshot))
                      .catch((e) => setErrorMsg(formatAppError(e)));
                  }}
                />
              )}
              {snapshot && (
                <ProfilesSection
                  snapshot={snapshot}
                  profiles={profiles}
                  dryRun={dryRun}
                  onSaveProfile={(p) => handleSaveProfile(p)}
                  onSelectProfile={(p) => handleSelectProfile(p)}
                  onDeleteProfile={(id) => handleDeleteProfile(id)}
                  onExportProfile={exportProfile}
                  onImportProfile={(t) => handleImportProfile(t)}
                  onRunCommand={(cmd, c) => void handleRunCommand(cmd, c)}
                  busy={busy}
                />
              )}
            </>
          )}

          {section === "power" && (
            <>
          {activeSession?.receiver_settings && (
            <ReceiverPanel key={activeSession.runtime_id + activeSession.receiver_settings.digest + String(activeSession.read_only_mode)}
              mode="power" settings={activeSession.receiver_settings} busy={busy}
              locked={activeSession.read_only_mode} plan={handlePlanPersistent} confirm={handleConfirmUniversalPlan} />
          )}
          {activeSession && !snapshot && !activeSession.hidpp_snapshot?.battery && (
            <UniversalPowerPanel session={activeSession} device={appSnapshot?.discovered_devices.find(d => d.runtime_id === activeSession.runtime_id)} />
          )}
          {activeSession?.hidpp_snapshot && (
            <LogitechControlPanel key={activeSession.runtime_id + ":" + activeSession.session_generation + ":" + activeSession.hidpp_snapshot.device_index + ":" + String(activeSession.read_only_mode)}
                  hidpp={activeSession.hidpp_snapshot}
                  readOnlyMode={activeSession.read_only_mode}
                  busy={busy}
                  mode="power"
                  onExecute={handleExecuteUniversalAction}
                  onPlanPersistent={handlePlanPersistent}
                  onConfirmPlan={handleConfirmUniversalPlan}
                />
              )}
              {snapshot && (
                <PowerSection
                  snapshot={snapshot}
                  dryRun={dryRun}
                  onUpdateDraft={handleUpdateDraft}
                  onRunCommand={(cmd, c) => void handleRunCommand(cmd, c)}
                  busy={busy}
                />
              )}
            </>
          )}

          {section === "diagnostics" && (
            <>
              <SanitizedDiagnosticsPanel
                busy={busy}
                hasActiveSession={Boolean(activeSession)}
                onExportSanitized={async () => {
                  try {
                    return await appExportSanitizedDiagnostics();
                  } catch (err) {
                    setErrorMsg(formatAppError(err));
                    return null;
                  }
                }}
              />
              {snapshot && (
                <DiagnosticsSection
                  snapshot={snapshot}
                  onExportDiagnostics={exportDiagnosticsJson}
                  busy={busy}
                />
              )}
            </>
          )}

          {section === "settings" && snapshot && (
            <SettingsSection
              snapshot={snapshot}
              dryRun={dryRun}
              onToggleDryRun={setDryRun}
              onToggleReadOnly={(ro) => void handleToggleAulaReadOnly(ro)}
              busy={busy}
            />
          )}
          {section === "settings" && !snapshot && (
            <div className="rounded-xl border border-border bg-bg-surface p-5">
              <div className="text-sm font-semibold text-text-primary">
                Uygulama & Güvenlik Ayarları
              </div>
              <p className="mt-1 text-xs text-text-secondary">
              Kalıcı ayarlar için yazma kilidini açın ve işlem önizlemesini onaylayın.
              </p>
              <div className="mt-4 flex flex-wrap items-center gap-4">
                <label className="flex items-center gap-2 text-xs text-text-primary">
                  <input
                    type="checkbox"
                    checked={dryRun}
                    onChange={(e) => setDryRun(e.target.checked)}
                    className="h-4 w-4 rounded border-border"
                  />
                  Dry-Run (Donanıma yazmadan planla)
                </label>
                {activeSession && (
                  <span className="text-xs text-text-muted">
                Yazma erişimi {activeSession.read_only_mode ? "kilitli" : "açık"}
                  </span>
                )}
              </div>
            </div>
          )}
        </main>
      </div>
    </div>
  );
}

export default App;
