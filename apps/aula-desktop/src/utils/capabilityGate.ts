import type { ActiveDeviceSession, AppSnapshot, VerificationState } from "../types/systemcore";

export type AppSectionId =
  | "devices"
  | "overview"
  | "lighting"
  | "keys"
  | "macros"
  | "mouse"
  | "audio"
  | "profiles"
  | "power"
  | "diagnostics"
  | "settings";

/**
 * Rejects out-of-order or stale snapshots from earlier session generations or revisions.
 */
export function isStaleAppSnapshot(
  prev: AppSnapshot | null,
  incoming: AppSnapshot
): boolean {
  if (!prev) return false;
  if (incoming.session_generation < prev.session_generation) return true;
  if (
    incoming.session_generation === prev.session_generation &&
    incoming.revision < prev.revision
  ) {
    return true;
  }
  return false;
}

export function isCapabilityVerified(
  session: ActiveDeviceSession | null | undefined,
  capabilityName: string
): boolean {
  if (!session) return false;
  return session.capabilities.some(
    (c) =>
      c.capability === capabilityName &&
      c.state.status === "supported" &&
      c.verification === "verified"
  );
}

/**
 * Computes which navigation sections are enabled for the currently selected device & transport.
 * Unknown or unverified Bluetooth/USB devices never expose unverified vendor controls.
 */
export function visibleSectionsForSession(
  session: ActiveDeviceSession | null | undefined
): AppSectionId[] {
  if (!session) {
    return ["devices", "profiles", "settings"];
  }

  const hasLighting =
    isCapabilityVerified(session, "lamp_array_lighting") ||
    isCapabilityVerified(session, "rgb_control") ||
    isCapabilityVerified(session, "per_key_rgb") ||
    isCapabilityVerified(session, "side_lighting");
  const hasKeys =
    isCapabilityVerified(session, "key_remap") ||
    isCapabilityVerified(session, "fn_lock_control") ||
    isCapabilityVerified(session, "shortcut_customization") ||
    isCapabilityVerified(session, "os_layout_mode") ||
    isCapabilityVerified(session, "key_disable_control");
  const hasMacros = isCapabilityVerified(session, "macros");
  const hasMouse = isCapabilityVerified(session, "mouse_dpi_control");
  const hasAudio =
    isCapabilityVerified(session, "audio_volume_control") ||
    isCapabilityVerified(session, "audio_mute_control") ||
    isCapabilityVerified(session, "mic_volume_control") ||
    isCapabilityVerified(session, "mic_mute_control");
  const hasPower =
    !!session.bluetooth_snapshot || !!session.hidpp_snapshot || session.transport === "receiver" ||
    session.transport === "bluetooth_le" || session.transport === "bluetooth_classic" ||
    isCapabilityVerified(session, "sleep_settings") ||
    isCapabilityVerified(session, "debounce_settings") ||
    isCapabilityVerified(session, "battery_read") ||
    isCapabilityVerified(session, "host_switching");

  const sections: AppSectionId[] = ["devices", "overview"];
  if (hasLighting && (session.aula_snapshot || session.receiver_settings || session.lamp_array)) sections.push("lighting");
  if (hasKeys && (session.aula_snapshot || session.hidpp_snapshot)) sections.push("keys");
  if (hasMacros && session.aula_snapshot) sections.push("macros");
  if (hasMouse && session.hidpp_snapshot?.dpi) sections.push("mouse");
  if (hasAudio && session.audio_endpoints?.length) sections.push("audio");
  sections.push("profiles");
  if (hasPower) sections.push("power");
  sections.push("diagnostics", "settings");
  return sections;
}

export function verificationLabel(state: VerificationState): string {
  switch (state) {
    case "verified":
      return "Verified";
    case "partial":
      return "Partial";
    case "unverified":
    default:
      return "Unverified";
  }
}
