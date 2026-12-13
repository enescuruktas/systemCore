use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// Physical key coordinate and metadata for the 87-key ANSI TKL AULA F87 / F87 Pro layout.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KeyPosition {
    pub id: String,
    pub label: String,
    pub row: u8,
    pub col: u8,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub matrix_index: u8,
    pub is_function_key: bool,
    pub default_hid_usage: u8,
}

struct KeySpec {
    id: &'static str,
    label: &'static str,
    width: f32,
    gap_before: f32,
    matrix_index: u8,
    hid_usage: u8,
    is_fn: bool,
}

const fn k(
    id: &'static str,
    label: &'static str,
    width: f32,
    gap_before: f32,
    matrix_index: u8,
    hid_usage: u8,
) -> KeySpec {
    KeySpec {
        id,
        label,
        width,
        gap_before,
        matrix_index,
        hid_usage,
        is_fn: false,
    }
}

const fn k_fn(
    id: &'static str,
    label: &'static str,
    width: f32,
    gap_before: f32,
    matrix_index: u8,
    hid_usage: u8,
) -> KeySpec {
    KeySpec {
        id,
        label,
        width,
        gap_before,
        matrix_index,
        hid_usage,
        is_fn: true,
    }
}

/// Returns the canonical 87-key ANSI Tenkeyless (TKL) keyboard layout used by AULA F87 / F87 Pro.
///
/// Row distribution: 16 + 17 + 17 + 13 + 13 + 11 = 87 physical keys.
/// `matrix_index` stores the verified hardware matrix slot (`0..=101`) from `Dev/kb/F87PRO/KB.ini`.
pub fn tkl_87_ansi_layout() -> Vec<KeyPosition> {
    let rows: [&[KeySpec]; 6] = [
        // Row 0: Function row + Nav top (16 keys)
        &[
            k("esc", "Esc", 1.0, 0.0, 0, 0x29),
            k("f1", "F1", 1.0, 1.0, 12, 0x3A),
            k("f2", "F2", 1.0, 0.0, 18, 0x3B),
            k("f3", "F3", 1.0, 0.0, 24, 0x3C),
            k("f4", "F4", 1.0, 0.0, 30, 0x3D),
            k("f5", "F5", 1.0, 0.5, 36, 0x3E),
            k("f6", "F6", 1.0, 0.0, 42, 0x3F),
            k("f7", "F7", 1.0, 0.0, 48, 0x40),
            k("f8", "F8", 1.0, 0.0, 54, 0x41),
            k("f9", "F9", 1.0, 0.5, 60, 0x42),
            k("f10", "F10", 1.0, 0.0, 66, 0x43),
            k("f11", "F11", 1.0, 0.0, 72, 0x44),
            k("f12", "F12", 1.0, 0.0, 78, 0x45),
            k("prtsc", "PrtSc", 1.0, 0.35, 84, 0x46),
            k("scrlk", "ScrLk", 1.0, 0.0, 90, 0x47),
            k("pause", "Pause", 1.0, 0.0, 96, 0x48),
        ],
        // Row 1: Number row + Ins/Home/PgUp (17 keys)
        &[
            k("grave", "` ~", 1.0, 0.0, 1, 0x35),
            k("digit1", "1", 1.0, 0.0, 7, 0x1E),
            k("digit2", "2", 1.0, 0.0, 13, 0x1F),
            k("digit3", "3", 1.0, 0.0, 19, 0x20),
            k("digit4", "4", 1.0, 0.0, 25, 0x21),
            k("digit5", "5", 1.0, 0.0, 31, 0x22),
            k("digit6", "6", 1.0, 0.0, 37, 0x23),
            k("digit7", "7", 1.0, 0.0, 43, 0x24),
            k("digit8", "8", 1.0, 0.0, 49, 0x25),
            k("digit9", "9", 1.0, 0.0, 55, 0x26),
            k("digit0", "0", 1.0, 0.0, 61, 0x27),
            k("minus", "- _", 1.0, 0.0, 67, 0x2D),
            k("equal", "= +", 1.0, 0.0, 73, 0x2E),
            k("backspace", "Backspace", 2.0, 0.0, 79, 0x2A),
            k("ins", "Ins", 1.0, 0.35, 85, 0x49),
            k("home", "Home", 1.0, 0.0, 91, 0x4A),
            k("pgup", "PgUp", 1.0, 0.0, 97, 0x4B),
        ],
        // Row 2: QWERTY row + Del/End/PgDn (17 keys)
        &[
            k("tab", "Tab", 1.5, 0.0, 2, 0x2B),
            k("q", "Q", 1.0, 0.0, 8, 0x14),
            k("w", "W", 1.0, 0.0, 14, 0x1A),
            k("e", "E", 1.0, 0.0, 20, 0x08),
            k("r", "R", 1.0, 0.0, 26, 0x15),
            k("t", "T", 1.0, 0.0, 32, 0x17),
            k("y", "Y", 1.0, 0.0, 38, 0x1C),
            k("u", "U", 1.0, 0.0, 44, 0x18),
            k("i", "I", 1.0, 0.0, 50, 0x0C),
            k("o", "O", 1.0, 0.0, 56, 0x12),
            k("p", "P", 1.0, 0.0, 62, 0x13),
            k("lbracket", "[", 1.0, 0.0, 68, 0x2F),
            k("rbracket", "]", 1.0, 0.0, 74, 0x30),
            k("backslash", "\\", 1.5, 0.0, 80, 0x31),
            k("del", "Del", 1.0, 0.35, 86, 0x4C),
            k("end", "End", 1.0, 0.0, 92, 0x4D),
            k("pgdn", "PgDn", 1.0, 0.0, 98, 0x4E),
        ],
        // Row 3: Home row (13 keys)
        &[
            k("caps", "Caps", 1.75, 0.0, 3, 0x39),
            k("a", "A", 1.0, 0.0, 9, 0x04),
            k("s", "S", 1.0, 0.0, 15, 0x16),
            k("d", "D", 1.0, 0.0, 21, 0x07),
            k("f", "F", 1.0, 0.0, 27, 0x09),
            k("g", "G", 1.0, 0.0, 33, 0x0A),
            k("h", "H", 1.0, 0.0, 39, 0x0B),
            k("j", "J", 1.0, 0.0, 45, 0x0D),
            k("k", "K", 1.0, 0.0, 51, 0x0E),
            k("l", "L", 1.0, 0.0, 57, 0x0F),
            k("semicolon", "; :", 1.0, 0.0, 63, 0x33),
            k("quote", "' \"", 1.0, 0.0, 69, 0x34),
            k("enter", "Enter", 2.25, 0.0, 81, 0x28),
        ],
        // Row 4: Shift row + Up arrow (13 keys)
        &[
            k("lshift", "LShift", 2.25, 0.0, 4, 0xE1),
            k("z", "Z", 1.0, 0.0, 10, 0x1D),
            k("x", "X", 1.0, 0.0, 16, 0x1B),
            k("c", "C", 1.0, 0.0, 22, 0x06),
            k("v", "V", 1.0, 0.0, 28, 0x19),
            k("b", "B", 1.0, 0.0, 34, 0x05),
            k("n", "N", 1.0, 0.0, 40, 0x11),
            k("m", "M", 1.0, 0.0, 46, 0x10),
            k("comma", ", <", 1.0, 0.0, 52, 0x36),
            k("period", ". >", 1.0, 0.0, 58, 0x37),
            k("slash", "/ ?", 1.0, 0.0, 64, 0x38),
            k("rshift", "RShift", 2.75, 0.0, 82, 0xE5),
            k("up", "↑", 1.0, 1.35, 94, 0x52),
        ],
        // Row 5: Bottom modifier row + Left/Down/Right arrows (11 keys)
        &[
            k("lctrl", "LCtrl", 1.25, 0.0, 5, 0xE0),
            k("lwin", "Win", 1.25, 0.0, 11, 0xE3),
            k("lalt", "LAlt", 1.25, 0.0, 17, 0xE2),
            k("space", "Space", 6.25, 0.0, 35, 0x2C),
            k("ralt", "RAlt", 1.25, 0.0, 53, 0xE6),
            k_fn("fn", "Fn", 1.25, 0.0, 59, 0x00),
            k("menu", "Menu", 1.25, 0.0, 65, 0x65),
            k("rctrl", "RCtrl", 1.25, 0.0, 83, 0xE4),
            k("left", "←", 1.0, 0.35, 89, 0x50),
            k("down", "↓", 1.0, 0.0, 95, 0x51),
            k("right", "→", 1.0, 0.0, 101, 0x4F),
        ],
    ];

    let mut out = Vec::with_capacity(87);

    for (row_idx, row_specs) in rows.iter().enumerate() {
        let mut cursor_x = 0.0_f32;
        let y = if row_idx == 0 {
            0.0_f32
        } else {
            row_idx as f32 + 0.25_f32
        };

        for (col_idx, spec) in row_specs.iter().enumerate() {
            cursor_x += spec.gap_before;
            out.push(KeyPosition {
                id: spec.id.to_string(),
                label: spec.label.to_string(),
                row: row_idx as u8,
                col: col_idx as u8,
                x: cursor_x,
                y,
                width: spec.width,
                matrix_index: spec.matrix_index,
                is_function_key: spec.is_fn,
                default_hid_usage: spec.hid_usage,
            });
            cursor_x += spec.width;
        }
    }

    out
}

/// Set of valid physical key IDs in the 87-key TKL ANSI layout.
pub fn valid_key_ids() -> HashSet<String> {
    tkl_87_ansi_layout().into_iter().map(|k| k.id).collect()
}

/// Returns the verified F87 Pro hardware matrix slot (`0..=101`) for a physical key ID.
pub fn hardware_slot_for_key_id(key_id: &str) -> Option<u8> {
    tkl_87_ansi_layout()
        .into_iter()
        .find(|k| k.id == key_id)
        .map(|k| k.matrix_index)
}

/// Returns the physical key ID corresponding to a verified F87 Pro hardware matrix slot.
pub fn key_id_for_hardware_slot(slot: u8) -> Option<String> {
    tkl_87_ansi_layout()
        .into_iter()
        .find(|k| k.matrix_index == slot)
        .map(|k| k.id)
}

/// Set of valid verified hardware matrix slot indices (`0..=101`) for the 87 physical keys.
pub fn valid_hardware_slots() -> HashSet<u8> {
    tkl_87_ansi_layout()
        .into_iter()
        .map(|k| k.matrix_index)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ansi_tkl_layout_contains_exactly_87_unique_keys_and_verified_slots() {
        let keys = tkl_87_ansi_layout();
        assert_eq!(keys.len(), 87);

        let ids: HashSet<&str> = keys.iter().map(|k| k.id.as_str()).collect();
        assert_eq!(ids.len(), 87);

        let indices: HashSet<u8> = keys.iter().map(|k| k.matrix_index).collect();
        assert_eq!(indices.len(), 87);
        assert!(indices.iter().all(|&slot| slot <= 101));

        assert_eq!(hardware_slot_for_key_id("esc"), Some(0));
        assert_eq!(hardware_slot_for_key_id("f1"), Some(12));
        assert_eq!(hardware_slot_for_key_id("f12"), Some(78));
        assert_eq!(hardware_slot_for_key_id("a"), Some(9));
        assert_eq!(hardware_slot_for_key_id("b"), Some(34));
        assert_eq!(hardware_slot_for_key_id("space"), Some(35));
        assert_eq!(hardware_slot_for_key_id("fn"), Some(59));
        assert_eq!(hardware_slot_for_key_id("pause"), Some(96));
        assert_eq!(hardware_slot_for_key_id("right"), Some(101));
        assert_eq!(key_id_for_hardware_slot(59).as_deref(), Some("fn"));
        assert_eq!(valid_hardware_slots().len(), 87);
    }
}
