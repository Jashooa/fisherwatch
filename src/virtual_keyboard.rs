use anyhow::Result;
use evdev::{AttributeSet, KeyCode, KeyEvent, uinput::VirtualDevice};
use rand::Rng;
use std::{thread::sleep, time::Duration};

use crate::config::Config;

pub struct VirtualKeyboard {
    device: VirtualDevice,
}

impl VirtualKeyboard {
    /// Create a new virtual keyboard that registers all keys needed by the config.
    pub fn new(config: &Config) -> Result<Self> {
        let mut keyset = AttributeSet::<KeyCode>::new();
        for key in config.required_keys() {
            keyset.insert(key);
        }

        let device = VirtualDevice::builder()?
            .name("fish-watch-vkbd")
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

    /// Convenience: tap a key, then sleep for a randomised interval in the
    /// given range (milliseconds) before returning. Useful for pacing
    /// sequential key presses.
    pub fn tap_with_delay(
        &mut self,
        key: KeyCode,
        delay_min_ms: u64,
        delay_max_ms: u64,
    ) -> Result<()> {
        self.tap(key)?;
        let delay = rand::rng().random_range(delay_min_ms..=delay_max_ms);
        sleep(Duration::from_millis(delay));
        Ok(())
    }
}
