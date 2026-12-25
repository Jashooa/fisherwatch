use eframe::egui::Key;
use evdev::KeyCode;

// The same map defines capture, rendering, and which key codes a settings
// file may enable. The virtual keyboard emits a single unmodified key.
const KEYS: &[(Key, KeyCode)] = &[
    (Key::Num0, KeyCode::KEY_0),
    (Key::Num1, KeyCode::KEY_1),
    (Key::Num2, KeyCode::KEY_2),
    (Key::Num3, KeyCode::KEY_3),
    (Key::Num4, KeyCode::KEY_4),
    (Key::Num5, KeyCode::KEY_5),
    (Key::Num6, KeyCode::KEY_6),
    (Key::Num7, KeyCode::KEY_7),
    (Key::Num8, KeyCode::KEY_8),
    (Key::Num9, KeyCode::KEY_9),
    (Key::A, KeyCode::KEY_A),
    (Key::B, KeyCode::KEY_B),
    (Key::C, KeyCode::KEY_C),
    (Key::D, KeyCode::KEY_D),
    (Key::E, KeyCode::KEY_E),
    (Key::F, KeyCode::KEY_F),
    (Key::G, KeyCode::KEY_G),
    (Key::H, KeyCode::KEY_H),
    (Key::I, KeyCode::KEY_I),
    (Key::J, KeyCode::KEY_J),
    (Key::K, KeyCode::KEY_K),
    (Key::L, KeyCode::KEY_L),
    (Key::M, KeyCode::KEY_M),
    (Key::N, KeyCode::KEY_N),
    (Key::O, KeyCode::KEY_O),
    (Key::P, KeyCode::KEY_P),
    (Key::Q, KeyCode::KEY_Q),
    (Key::R, KeyCode::KEY_R),
    (Key::S, KeyCode::KEY_S),
    (Key::T, KeyCode::KEY_T),
    (Key::U, KeyCode::KEY_U),
    (Key::V, KeyCode::KEY_V),
    (Key::W, KeyCode::KEY_W),
    (Key::X, KeyCode::KEY_X),
    (Key::Y, KeyCode::KEY_Y),
    (Key::Z, KeyCode::KEY_Z),
    (Key::F1, KeyCode::KEY_F1),
    (Key::F2, KeyCode::KEY_F2),
    (Key::F3, KeyCode::KEY_F3),
    (Key::F4, KeyCode::KEY_F4),
    (Key::F5, KeyCode::KEY_F5),
    (Key::F6, KeyCode::KEY_F6),
    (Key::F7, KeyCode::KEY_F7),
    (Key::F8, KeyCode::KEY_F8),
    (Key::F9, KeyCode::KEY_F9),
    (Key::F10, KeyCode::KEY_F10),
    (Key::F11, KeyCode::KEY_F11),
    (Key::F12, KeyCode::KEY_F12),
    (Key::Minus, KeyCode::KEY_MINUS),
    (Key::Equals, KeyCode::KEY_EQUAL),
    (Key::OpenBracket, KeyCode::KEY_LEFTBRACE),
    (Key::CloseBracket, KeyCode::KEY_RIGHTBRACE),
    (Key::Semicolon, KeyCode::KEY_SEMICOLON),
    (Key::Quote, KeyCode::KEY_APOSTROPHE),
    (Key::Backtick, KeyCode::KEY_GRAVE),
    (Key::Backslash, KeyCode::KEY_BACKSLASH),
    (Key::Comma, KeyCode::KEY_COMMA),
    (Key::Period, KeyCode::KEY_DOT),
    (Key::Slash, KeyCode::KEY_SLASH),
];

pub(crate) fn key_code(physical: Key) -> Option<KeyCode> {
    KEYS.iter()
        .find(|(key, _)| *key == physical)
        .map(|&(_, code)| code)
}

fn physical_key(code: KeyCode) -> Option<Key> {
    KEYS.iter()
        .find(|(_, value)| *value == code)
        .map(|&(key, _)| key)
}

pub(crate) fn is_supported(code: KeyCode) -> bool {
    physical_key(code).is_some()
}

pub(crate) fn key_label(code: KeyCode) -> &'static str {
    match physical_key(code).expect("validated key binding") {
        Key::Quote => "'",
        key => key.symbol_or_name(),
    }
}
