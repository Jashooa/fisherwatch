use evdev::KeyCode;
use std::time::Duration;

/// Central configuration for the fishing bot.
#[derive(Debug, Clone)]
pub(crate) struct Config {
    /// The key to press to cast the fishing line (default: 1).
    pub(crate) cast_key: KeyCode,
    /// The key to press to interact with the bobber (default: 6).
    pub(crate) interact_key: KeyCode,
    /// The key bound to the lure item.
    pub(crate) lure_key: KeyCode,
    /// The key bound to the fishing rod.
    pub(crate) fishing_rod_key: KeyCode,
    /// Time between lure applications.
    pub(crate) lure_duration: Duration,
    /// RMS amplitude threshold (in dB) above which a splash is detected.
    pub(crate) db_threshold: f32,
    /// How long to wait after casting before listening (lets the cast animation/sound finish).
    pub(crate) cast_delay: Duration,
    /// Maximum time to wait for a splash before re-casting.
    pub(crate) listen_timeout: Duration,
    /// Minimum reaction delay between detecting a splash and pressing the interact key.
    pub(crate) react_delay_min: Duration,
    /// Maximum reaction delay between detecting a splash and pressing the interact key.
    pub(crate) react_delay_max: Duration,
    /// Minimum delay after looting / before the next cast (covers loot window + GCD).
    pub(crate) recast_delay_min: Duration,
    /// Maximum delay after looting / before the next cast (covers loot window + GCD).
    pub(crate) recast_delay_max: Duration,
    /// Cooldown after a splash detection to ignore further spikes (prevents double-triggers).
    pub(crate) detection_cooldown: Duration,
    /// Substring to match against the `application.name` property of PipeWire nodes.
    /// Used to automatically discover WoW's audio output node without any manual
    /// PipeWire/loopback setup. Case-insensitive.
    pub(crate) app_name_match: String,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            cast_key: KeyCode::KEY_0,
            interact_key: KeyCode::KEY_0,
            lure_key: KeyCode::KEY_0,
            fishing_rod_key: KeyCode::KEY_0,
            lure_duration: Duration::from_secs(600),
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
