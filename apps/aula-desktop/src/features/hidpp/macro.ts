import type { MacroStep, SoftwareAction } from "../../types/systemcore";

export interface KeyDef { label: string; usage: number; group: string }
const named: [string, number, string][] = [
  ["Ctrl", 224, "Değiştirici"], ["Shift", 225, "Değiştirici"], ["Alt", 226, "Değiştirici"], ["Win", 227, "Değiştirici"],
  ["Enter", 40, "Özel"], ["Esc", 41, "Özel"], ["Backspace", 42, "Özel"], ["Tab", 43, "Özel"], ["Boşluk", 44, "Özel"],
];
export const KEYS: KeyDef[] = [
  ...named.slice(0, 4).map(([label, usage, group]) => ({ label, usage, group })),
  ...Array.from({ length: 26 }, (_, i) => ({ label: String.fromCharCode(65 + i), usage: 4 + i, group: "Harf" })),
  ...Array.from({ length: 10 }, (_, i) => ({ label: String((i + 1) % 10), usage: i < 9 ? 30 + i : 39, group: "Rakam" })),
  ...Array.from({ length: 12 }, (_, i) => ({ label: `F${i + 1}`, usage: 58 + i, group: "F tuşları" })),
  ...named.slice(4).map(([label, usage, group]) => ({ label, usage, group })),
  ...([["Yukarı", 82], ["Aşağı", 81], ["Sol", 80], ["Sağ", 79], ["Insert", 73], ["Delete", 76], ["Home", 74], ["End", 77], ["Page Up", 75], ["Page Down", 78]] as [string, number][])
    .map(([label, usage]) => ({ label, usage, group: "Gezinme" })),
];
export const keyLabel = (u: number) => KEYS.find(k => k.usage === u)?.label ?? `0x${u.toString(16)}`;

/** Visual block: a key combination (pressed together) or a pause. */
export type Block = { type: "combo"; keys: number[] } | { type: "delay"; ms: number };

export function blocksToSteps(blocks: Block[]): MacroStep[] {
  const steps: MacroStep[] = [];
  for (const b of blocks) {
    if (b.type === "delay") steps.push({ kind: "delay_ms", ms: Math.max(1, Math.min(b.ms, 30000)) });
    else {
      b.keys.forEach(h => steps.push({ kind: "key_down", hid_usage: h }));
      [...b.keys].reverse().forEach(h => steps.push({ kind: "key_up", hid_usage: h }));
    }
  }
  return steps;
}
export function validateBlocks(blocks: Block[]): string | null {
  if (blocks.length === 0) return "En az bir adım ekleyin.";
  if (blocks.some(b => b.type === "combo" && b.keys.length === 0)) return "Boş tuş adımı var.";
  const s = blocksToSteps(blocks);
  if (s.length > 64) return "Makro çok uzun (en fazla 64 iç adım).";
  const total = blocks.reduce((a, b) => a + (b.type === "delay" ? b.ms : 0), 0);
  if (total > 30000) return "Toplam bekleme 30 saniyeyi aşamaz.";
  return null;
}
export const blockText = (b: Block) => b.type === "delay" ? `${b.ms} ms bekle` : b.keys.map(keyLabel).join(" + ");

export interface SavedMacro { id: string; name: string; blocks: Block[]; repeat: number }
/** Software-managed library; stored locally only, never written to the keyboard. */
export interface SavedAssignment { kind: "power" | "macro" | "launch"; macroId?: string; program?: number; label: string }
/** `exe` empty = general profile; otherwise it applies while that application is in the foreground. */
export interface AssignProfile { id: string; name: string; exe?: string; assignments: Record<number, SavedAssignment> }

/** Builds the single action for one special key from every profile (general = fallback). */
export function buildAction(lib: Library, cid: number): SoftwareAction | null {
  const one = (a: SavedAssignment): SoftwareAction | null => {
    if (a.kind === "power") return { kind: "power" };
    if (a.kind === "launch") return a.program == null ? null : { kind: "launch", program: a.program };
    const m = lib.macros.find(x => x.id === a.macroId);
    return m ? { kind: "macro", steps: blocksToSteps(m.blocks), repeat: m.repeat } : null;
  };
  const rules: { exe: string; action: SoftwareAction }[] = [];
  let fallback: SoftwareAction | null = null;
  for (const p of lib.profiles) {
    const a = p.assignments[cid]; const act = a && one(a);
    if (!act) continue;
    if (p.exe) { if (!rules.some(r => r.exe === p.exe)) rules.push({ exe: p.exe, action: act }); }
    else if (!fallback) fallback = act;
  }
  if (!rules.length) return fallback;
  return { kind: "by_app", rules, fallback };
}
export interface Library { macros: SavedMacro[]; profiles: AssignProfile[]; active: string }

const KEY = "systemcore.k380s.library.v1";
const empty = (): Library => ({ macros: [], profiles: [{ id: "default", name: "Genel", assignments: {} }], active: "default" });
export function loadLibrary(): Library {
  try {
    const l = JSON.parse(localStorage.getItem(KEY) ?? "null") as Library | null;
    if (l && Array.isArray(l.macros) && Array.isArray(l.profiles) && l.profiles.length) return l;
  } catch { /* corrupted: start clean */ }
  return empty();
}
export function saveLibrary(l: Library) { localStorage.setItem(KEY, JSON.stringify(l)); }
export function importLibrary(text: string): Library {
  const l = JSON.parse(text) as Library;
  if (!Array.isArray(l.macros) || !Array.isArray(l.profiles) || !l.profiles.length) throw new Error("Geçersiz yedek dosyası");
  for (const m of l.macros) if (validateBlocks(m.blocks)) throw new Error(`Geçersiz makro: ${m.name}`);
  if (!l.profiles.some(p => p.id === l.active)) l.active = l.profiles[0].id;
  return l;
}
