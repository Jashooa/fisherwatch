use anyhow::Result;
use evdev::{AttributeSet, KeyCode, KeyEvent, uinput::VirtualDevice};
use rand::Rng;
use std::{thread::sleep, time::Duration};

use crate::config::Config;

// ---------------------------------------------------------------------------
// Virtual keyboard (uinput device)
// ---------------------------------------------------------------------------

pub(crate) struct VirtualKeyboard {
    device: VirtualDevice,
}

impl VirtualKeyboard {
    /// Create a new virtual keyboard that registers all keys needed by the config.
    pub(crate) fn new(config: &Config) -> Result<Self> {
        let mut keyset = AttributeSet::<KeyCode>::new();
        // AttributeSet is a bitset — inserting the same key twice is a no-op,
        // so no explicit deduplication is needed if cast_key == interact_key.
        keyset.insert(config.cast_key);
        keyset.insert(config.interact_key);
        keyset.insert(config.lure_key);
        keyset.insert(config.fishing_rod_key);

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
    pub(crate) fn tap(&mut self, key: KeyCode) -> Result<()> {
        let hold_ms = rand::rng().random_range(18..=45);

        self.device.emit(&[*KeyEvent::new(key, 1)])?;
        sleep(Duration::from_millis(hold_ms));
        self.device.emit(&[*KeyEvent::new(key, 0)])?;

        Ok(())
    }
}
