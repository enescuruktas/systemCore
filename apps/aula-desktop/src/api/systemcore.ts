import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { isTauriRuntime } from "./client";
import type {
  AppErrorDto,
  AppSnapshot,
  HardwareActionOutcome,
  HardwareActionPlan,
  HardwareActionRequest,
  LegacyMigrationStatus,
  ProtocolProfile,
  PublicSanitizedDiagnostic,
  WriteApprovalToken,
} from "../types/systemcore";

const ERROR_CODE_TR: Record<string, string> = {
  invalid_request: "Geçersiz istek",
  device_not_found: "Aygıt bulunamadı",
  storage_error: "Depolama hatası",
  cancelled: "İptal edildi",
  timeout: "Zaman aşımı",
  platform_error: "Platform hatası",
  policy_read_only_mode: "Salt okunur mod",
  policy_forbidden_operation: "İzin verilmeyen işlem",
  policy_unverified_operation: "Doğrulanmamış işlem",
};

export function formatAppError(err: unknown): string {
  if (typeof err === "object" && err !== null && "message" in err) {
    const dto = err as AppErrorDto;
    const label = dto.code ? (ERROR_CODE_TR[dto.code] ?? dto.code) : "";
    return label ? `[${label}] ${dto.message}` : String(dto.message);
  }
  return String(err);
}

export async function appGetSnapshot(): Promise<AppSnapshot> {
  return invoke<AppSnapshot>("app_get_snapshot");
}

export async function appDiscoverDevices(includeUnpairedBt?: boolean): Promise<AppSnapshot> {
  return invoke<AppSnapshot>("app_discover_devices", { includeUnpairedBt });
}

export async function appSelectDevice(runtimeId: string): Promise<AppSnapshot> {
  return invoke<AppSnapshot>("app_select_device", { runtimeId });
}

export async function appAnalyzeSelected(allowUncachedGatt: boolean): Promise<AppSnapshot> {
  return invoke<AppSnapshot>("app_analyze_selected", { allowUncachedGatt });
}

export async function appReconnectSelected(): Promise<AppSnapshot> {
  return invoke<AppSnapshot>("app_reconnect_selected");
}

export async function appForgetDevice(bindingId: string): Promise<AppSnapshot> {
  return invoke<AppSnapshot>("app_forget_device", { bindingId });
}

export async function appSetReadOnly(
  readOnly: boolean,
  generation?: number
): Promise<AppSnapshot> {
  return invoke<AppSnapshot>("app_set_read_only", { readOnly, generation });
}

export async function appCancelOperation(): Promise<void> {
  return invoke<void>("app_cancel_operation");
}

export async function appExportSanitizedDiagnostics(): Promise<PublicSanitizedDiagnostic> {
  return invoke<PublicSanitizedDiagnostic>("app_export_sanitized_diagnostics");
}

export async function appListLocalProfiles(): Promise<ProtocolProfile[]> {
  return invoke<ProtocolProfile[]>("app_list_local_profiles");
}

export async function appSaveLocalProfile(rawJson: string): Promise<ProtocolProfile> {
  return invoke<ProtocolProfile>("app_save_local_profile", { rawJson });
}

export async function appImportLocalProfile(rawJson: string): Promise<ProtocolProfile> {
  return invoke<ProtocolProfile>("app_import_local_profile", { rawJson });
}

export async function appDeleteLocalProfile(profileId: string): Promise<void> {
  return invoke<void>("app_delete_local_profile", { profileId });
}

export async function appGetMigrationStatus(): Promise<LegacyMigrationStatus> {
  return invoke<LegacyMigrationStatus>("app_get_migration_status");
}

export async function appApproveLegacyMigration(): Promise<LegacyMigrationStatus> {
  return invoke<LegacyMigrationStatus>("app_approve_legacy_migration");
}

export async function appPlanAction(
  targetId: string,
  generation: number,
  request: HardwareActionRequest
): Promise<HardwareActionPlan> {
  return invoke<HardwareActionPlan>("app_plan_action", {
    targetId,
    generation,
    request,
  });
}

export async function appExecuteAction(
  targetId: string,
  generation: number,
  expectedRevision: number | null,
  request: HardwareActionRequest,
  dryRun: boolean,
  approvalToken?: WriteApprovalToken | null
): Promise<[HardwareActionOutcome, AppSnapshot]> {
  return invoke<[HardwareActionOutcome, AppSnapshot]>("app_execute_action", {
    targetId,
    generation,
    expectedRevision,
    request,
    dryRun,
    approvalToken: approvalToken ?? null,
  });
}

export async function subscribeSystemCoreState(
  handler: (snap: AppSnapshot) => void
): Promise<UnlistenFn> {
  if (!isTauriRuntime()) {
    return () => {};
  }
  return listen<AppSnapshot>("systemcore://state-changed", (event) => {
    handler(event.payload);
  });
}

export async function subscribePowerShortcut(handler: () => void): Promise<UnlistenFn> {
  if (!isTauriRuntime()) return () => {};
  return listen("systemcore://show-power", handler);
}

export function chooseShortcutProgram(): Promise<[number, string] | null> {
  return invoke<[number, string] | null>("app_choose_shortcut_program");
}
