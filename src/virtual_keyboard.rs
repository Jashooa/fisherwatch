use anyhow::Result;
use evdev::{AttributeSet, KeyCode, KeyEvent, uinput::VirtualDevice};
use rand::Rng;
use std::{thread::sleep, time::Duration};

use crate::config::Config;

const KEY_HOLD_MS: std::ops::RangeInclusive<u64> = 18..=45;

pub(crate) struct VirtualKeyboard {
    device: VirtualDevice,
}

impl VirtualKeyboard {
    /// Opening the control node checks permissions without registering a device.
    pub(crate) fn available() -> bool {
        VirtualDevice::builder().is_ok()
    }

    /// Create a new virtual keyboard that registers all keys needed by the config.
    pub(crate) fn new(config: &Config) -> Result<Self> {
        let mut keyset = AttributeSet::<KeyCode>::new();
        keyset.insert(config.cast_key);
        keyset.insert(config.interact_key);
        if config.lure_enabled {
            keyset.insert(config.lure_key);
            keyset.insert(config.fishing_rod_key);
        }

        let device = VirtualDevice::builder()?
            .name("fisherwatch-vkbd")
            .with_keys(&keyset)?
            .build()?;

        Ok(Self { device })
    }

    /// Press and release a key with a short, randomised hold duration to
    /// look a little more human.
    pub(crate) fn tap(&mut self, key: KeyCode) -> Result<()> {
        let hold_ms = rand::rng().random_range(KEY_HOLD_MS);

        self.device.emit(&[*KeyEvent::new(key, 1)])?;
        sleep(Duration::from_millis(hold_ms));
        self.device.emit(&[*KeyEvent::new(key, 0)])?;

        Ok(())
    }
}
