use anyhow::Result;
use evdev::{AttributeSet, KeyCode, KeyEvent, uinput::VirtualDevice};
use rand::Rng;
use std::{thread::sleep, time::Duration};

use crate::config::Config;

// ---------------------------------------------------------------------------
// Key-code helpers (used by the GUI config editor and anywhere else that
// needs a human-readable key list).
// ---------------------------------------------------------------------------

/// Keys the user can pick from in the config editor combo-boxes.
/// Covers digits, letters, F-keys, and common punctuation — enough for any
/// WoW key-bind.
pub const SELECTABLE_KEYS: &[KeyCode] = &[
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
pub fn key_label(key: KeyCode) -> String {
    let raw = format!("{:?}", key);
    raw.strip_prefix("KEY_").unwrap_or(&raw).to_string()
}

/// Find the index of `key` inside [`SELECTABLE_KEYS`], falling back to `0`
/// if the key isn't in the list.
pub fn key_index(key: KeyCode) -> usize {
    SELECTABLE_KEYS.iter().position(|&k| k == key).unwrap_or(0)
}

// ---------------------------------------------------------------------------
// Virtual keyboard (uinput device)
// ---------------------------------------------------------------------------

pub struct VirtualKeyboard {
    device: VirtualDevice,
}

impl VirtualKeyboard {
    /// Create a new virtual keyboard that registers all keys needed by the config.
    pub fn new(config: &Config) -> Result<Self> {
        let mut keyset = AttributeSet::<KeyCode>::new();
        // AttributeSet is a bitset — inserting the same key twice is a no-op,
        // so no explicit deduplication is needed if cast_key == interact_key.
        keyset.insert(config.cast_key);
        keyset.insert(config.interact_key);

        let device = VirtualDevice::builder()?
            .name("fisherwatch-vkbd")
            .with_keys(&keyset)?
            .build()?;

        // Give udev a moment to register the device so consumers (X11/Wayland)
        // can see it before we start emitting events.
        sleep(Duration::from_millis(200));

        Ok(Self { device })
    }

    /// Press and release a key with a short, randomised hold duration to
    /// look a little more human.
    pub fn tap(&mut self, key: KeyCode) -> Result<()> {
        let hold_ms = rand::rng().random_range(18..=45);

        self.device.emit(&[*KeyEvent::new(key, 1)])?;
        sleep(Duration::from_millis(hold_ms));
        self.device.emit(&[*KeyEvent::new(key, 0)])?;

        Ok(())
    }
}
