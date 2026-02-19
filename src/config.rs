use evdev::KeyCode;
use rand::Rng;
use std::time::Duration;

/// Central configuration for the fishing bot.
#[derive(Debug, Clone)]
pub struct Config {
    /// The key to press to cast the fishing line (default: 1).
    pub cast_key: KeyCode,
    /// The key to press to interact with the bobber (default: 6).
    pub interact_key: KeyCode,
    /// RMS amplitude threshold (in dB) above which a splash is detected.
    pub db_threshold: f32,
    /// How long to wait after casting before listening (lets the cast animation/sound finish).
    pub cast_delay: Duration,
    /// Maximum time to wait for a splash before re-casting.
    pub listen_timeout: Duration,
    /// Minimum reaction delay between detecting a splash and pressing the interact key.
    pub react_delay_min: Duration,
    /// Maximum reaction delay between detecting a splash and pressing the interact key.
    pub react_delay_max: Duration,
    /// Minimum delay after looting / before the next cast (covers loot window + GCD).
    pub recast_delay_min: Duration,
    /// Maximum delay after looting / before the next cast (covers loot window + GCD).
    pub recast_delay_max: Duration,
    /// Cooldown after a splash detection to ignore further spikes (prevents double-triggers).
    pub detection_cooldown: Duration,
    /// Substring to match against the `application.name` property of PipeWire nodes.
    /// Used to automatically discover WoW's audio output node without any manual
    /// PipeWire/loopback setup. Case-insensitive.
    pub app_name_match: String,
}

impl Config {
    /// Return a random Duration between `react_delay_min` and `react_delay_max`.
    pub fn react_delay(&self) -> Duration {
        let min_ms = self.react_delay_min.as_millis() as u64;
        let max_ms = self.react_delay_max.as_millis() as u64;
        let ms = rand::rng().random_range(min_ms..=max_ms);
        Duration::from_millis(ms)
    }

    /// Return a random Duration between `recast_delay_min` and `recast_delay_max`.
    pub fn recast_delay(&self) -> Duration {
        let min_ms = self.recast_delay_min.as_millis() as u64;
        let max_ms = self.recast_delay_max.as_millis() as u64;
        let ms = rand::rng().random_range(min_ms..=max_ms);
        Duration::from_millis(ms)
    }

    /// Return all key codes that the virtual keyboard needs to register.
    pub fn required_keys(&self) -> Vec<KeyCode> {
        let mut keys = vec![self.cast_key, self.interact_key];
        keys.dedup();
        keys
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            cast_key: KeyCode::KEY_0,
            interact_key: KeyCode::KEY_0,
            db_threshold: -22.0,
            cast_delay: Duration::from_millis(2000),
            listen_timeout: Duration::from_secs(25),
            react_delay_min: Duration::from_millis(250),
            react_delay_max: Duration::from_millis(850),
            recast_delay_min: Duration::from_millis(2500),
            recast_delay_max: Duration::from_millis(3000),
            detection_cooldown: Duration::from_millis(500),
            app_name_match: "World of Warcraft".to_string(),
        }
    }
}
