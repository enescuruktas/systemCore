import type { KeyBinding, KeyPosition, PerKeyColorEntry } from "../types/aula";

interface Props {
  keys: KeyPosition[];
  selectedKeyId: string | null;
  onSelectKey: (key: KeyPosition) => void;
  perKeyColors?: PerKeyColorEntry[];
  bindings?: KeyBinding[];
}

const UNIT_PX = 48;
const GAP_PX = 4;

export function KeyboardCanvas({
  keys,
  selectedKeyId,
  onSelectKey,
  perKeyColors = [],
  bindings = [],
}: Props) {
  const colorMap = new Map(perKeyColors.map((e) => [e.key_id, e.color]));
  const bindingMap = new Map(bindings.map((b) => [b.key_id, b]));

  return (
    <div className="keyboard-frame" role="region" aria-label="AULA F87 87 Tuşlu ANSI TKL Düzeni">
      <div className="keyboard-canvas">
        {keys.map((keyPos) => {
          const left = keyPos.x * UNIT_PX;
          const top = keyPos.y * 46;
          const width = keyPos.width * UNIT_PX - GAP_PX;
          const color = colorMap.get(keyPos.id);
          const binding = bindingMap.get(keyPos.id);
          const isSelected = selectedKeyId === keyPos.id;

          const borderBottomColor = color
            ? `rgb(${color.r}, ${color.g}, ${color.b})`
            : undefined;

          return (
            <button
              key={keyPos.id}
              type="button"
              className={`keycap ${isSelected ? "selected" : ""} ${
                keyPos.is_function_key ? "fn-locked" : ""
              }`}
              style={{
                left: `${left}px`,
                top: `${top}px`,
                width: `${width}px`,
                borderBottomWidth: color ? "4px" : undefined,
                borderBottomColor,
              }}
              title={`${keyPos.label} (matris #${keyPos.matrix_index}, HID 0x${keyPos.default_hid_usage
                .toString(16)
                .toUpperCase()
                .padStart(2, "0")})`}
              onClick={() => onSelectKey(keyPos)}
            >
              <span>{keyPos.label}</span>
              {binding && <span className="keycap-sub">Yeniden Ata</span>}
            </button>
          );
        })}
      </div>
    </div>
  );
}
