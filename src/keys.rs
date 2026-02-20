use evdev::KeyCode;

// ---------------------------------------------------------------------------
// Key-code helpers (used by the GUI config editor and config conversion).
// ---------------------------------------------------------------------------

/// Keys the user can pick from in the config editor combo-boxes.
/// Covers digits, letters, F-keys, and common punctuation — enough for any
/// WoW key-bind.
pub(crate) const SELECTABLE_KEYS: &[KeyCode] = &[
    KeyCode::KEY_0,
    KeyCode::KEY_1,
    KeyCode::KEY_2,
    KeyCode::KEY_3,
    KeyCode::KEY_4,
    KeyCode::KEY_5,
    KeyCode::KEY_6,
    KeyCode::KEY_7,
    KeyCode::KEY_8,
    KeyCode::KEY_9,
    KeyCode::KEY_A,
    KeyCode::KEY_B,
    KeyCode::KEY_C,
    KeyCode::KEY_D,
    KeyCode::KEY_E,
    KeyCode::KEY_F,
    KeyCode::KEY_G,
    KeyCode::KEY_H,
    KeyCode::KEY_I,
    KeyCode::KEY_J,
    KeyCode::KEY_K,
    KeyCode::KEY_L,
    KeyCode::KEY_M,
    KeyCode::KEY_N,
    KeyCode::KEY_O,
    KeyCode::KEY_P,
    KeyCode::KEY_Q,
    KeyCode::KEY_R,
    KeyCode::KEY_S,
    KeyCode::KEY_T,
    KeyCode::KEY_U,
    KeyCode::KEY_V,
    KeyCode::KEY_W,
    KeyCode::KEY_X,
    KeyCode::KEY_Y,
    KeyCode::KEY_Z,
    KeyCode::KEY_F1,
    KeyCode::KEY_F2,
    KeyCode::KEY_F3,
    KeyCode::KEY_F4,
    KeyCode::KEY_F5,
    KeyCode::KEY_F6,
    KeyCode::KEY_F7,
    KeyCode::KEY_F8,
    KeyCode::KEY_F9,
    KeyCode::KEY_F10,
    KeyCode::KEY_F11,
    KeyCode::KEY_F12,
    KeyCode::KEY_MINUS,
    KeyCode::KEY_EQUAL,
    KeyCode::KEY_LEFTBRACE,
    KeyCode::KEY_RIGHTBRACE,
    KeyCode::KEY_SEMICOLON,
    KeyCode::KEY_APOSTROPHE,
    KeyCode::KEY_GRAVE,
    KeyCode::KEY_BACKSLASH,
    KeyCode::KEY_COMMA,
    KeyCode::KEY_DOT,
    KeyCode::KEY_SLASH,
];

/// Pretty-print a [`KeyCode`] for the UI — strips the `KEY_` prefix so
/// `KEY_F1` becomes `"F1"`, `KEY_0` becomes `"0"`, etc.
pub(crate) fn key_label(key: KeyCode) -> String {
    let raw = format!("{:?}", key);
    raw.strip_prefix("KEY_").unwrap_or(&raw).to_string()
}

/// Find the index of `key` inside [`SELECTABLE_KEYS`], falling back to `0`
/// if the key isn't in the list.
pub(crate) fn key_index(key: KeyCode) -> usize {
    SELECTABLE_KEYS.iter().position(|&k| k == key).unwrap_or(0)
}
