import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  AulaDiagnosticsBundle,
  AulaErrorDto,
  AulaProfile,
  AulaStateSnapshot,
  CommandOutcome,
  CommandRequest,
  KeyPosition,
} from "../types/aula";

export function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

export function formatIpcError(err: unknown): string {
  if (typeof err === "object" && err !== null && "message" in err) {
    const dto = err as AulaErrorDto;
    return dto.code ? `[${dto.code}] ${dto.message}` : String(dto.message);
  }
  return String(err);
}

export async function getSnapshot(): Promise<AulaStateSnapshot> {
  return invoke<AulaStateSnapshot>("get_snapshot");
}

export async function refreshHardware(): Promise<AulaStateSnapshot> {
  return invoke<AulaStateSnapshot>("refresh_hardware");
}

export async function getKeyboardLayout(): Promise<KeyPosition[]> {
  return invoke<KeyPosition[]>("get_keyboard_layout");
}

export async function executeCommand(
  request: CommandRequest,
  generation?: number
): Promise<CommandOutcome> {
  return invoke<CommandOutcome>("execute_command", { request, generation });
}

export async function setReadOnlyMode(
  readOnly: boolean,
  generation?: number
): Promise<AulaStateSnapshot> {
  return invoke<AulaStateSnapshot>("set_read_only_mode", { readOnly, generation });
}

export async function setActiveProfile(profile: AulaProfile): Promise<AulaStateSnapshot> {
  return invoke<AulaStateSnapshot>("set_active_profile", { profile });
}

export async function listProfiles(): Promise<AulaProfile[]> {
  return invoke<AulaProfile[]>("list_profiles");
}

export async function saveProfile(profile: AulaProfile): Promise<AulaProfile> {
  return invoke<AulaProfile>("save_profile", { profile });
}

export async function deleteProfile(id: string): Promise<void> {
  return invoke<void>("delete_profile", { id });
}

export async function exportProfile(profile: AulaProfile): Promise<string> {
  return invoke<string>("export_profile", { profile });
}

export async function importProfile(jsonText: string): Promise<AulaProfile> {
  return invoke<AulaProfile>("import_profile", { jsonText });
}

export async function getDiagnostics(): Promise<AulaDiagnosticsBundle> {
  return invoke<AulaDiagnosticsBundle>("get_diagnostics");
}

export async function exportDiagnosticsJson(): Promise<string> {
  return invoke<string>("export_diagnostics_json");
}

export async function subscribeStateChanges(
  handler: (snap: AulaStateSnapshot) => void
): Promise<UnlistenFn> {
  if (!isTauriRuntime()) {
    return () => {};
  }
  return listen<AulaStateSnapshot>("aula://state-changed", (event) => {
    handler(event.payload);
  });
}
