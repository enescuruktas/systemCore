pub mod rf24;
pub mod wired_520;
pub mod wireless_20;

pub use wired_520::{
    AllowedOpcode, BLOCK_SIGNATURE, CUSTOM_PER_KEY_EFFECT_ID, F87_IDENTITY_FINGERPRINT,
    F87PRO_ALT_IDENTITY_FINGERPRINT, F87PRO_IDENTITY_FINGERPRINT, FEATURE_CMD_REPORT_ID,
    FEATURE_CMD_REPORT_LEN, FEATURE_DATA_REPORT_ID, FEATURE_DATA_REPORT_LEN, LED_BLOCK_LEN,
    LED_MASK, LED_SIG_OFFSET, MACRO_CHUNK_COUNT, MACRO_TABLE_LEN, MATRIX_LAYER_LEN,
    MATRIX_SIG_OFFSET, PER_KEY_BLOCK_LEN, PER_KEY_COMPACT_LEN, PER_KEY_PLANE_LEN, ParsedLedBlock,
    RGB_PALETTE_LEN, RGB_SIG_OFFSET, SUPPORTED_LED_EFFECT_IDS, SUPPORTED_SLEEP_MINUTES,
    TransferStep, WIRED_LIVE_HEADER, WIRED_LIVE_MAX_KEYS, Wired520Codec, WiredReportFrame,
    apply_custom_per_key_mode_to_led_block, apply_debounce_to_led_block, apply_keymap_layer,
    apply_lighting_to_led_block, apply_per_key_colors, apply_primary_color_to_palette,
    apply_side_light_to_led_block, apply_sleep_minutes_to_led_block, build_feature_frame,
    build_macro_chunk_request, build_plan_for_command, build_read_request,
    build_volatile_realtime_frame, check_led_write, check_matrix_write, check_per_key_write,
    check_rgb_write, decode_key_action, decode_macro_blob, decode_wired_frame, effect_to_hw_id,
    encode_key_action, encode_macro_blob, encode_wired_frame, extract_keymap_bindings,
    extract_per_key_colors, hw_byte_to_side_mode, hw_id_to_effect, identify_model,
    led_signature_ok, macro_slot_map, matrix_signature_ok, parse_feature_response, parse_led_block,
    parse_macro_table, read_palette_color, rgb_signature_ok, rgb_to_side_color_index,
    side_color_index_to_rgb, side_mode_to_hw_byte, slot_label_for_debug, sum_checksum_u8,
    upsert_macro_in_table,
};
