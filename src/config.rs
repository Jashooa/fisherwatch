use evdev::KeyCode;
use std::time::Duration;

/// Central configuration for the fishing bot.
#[derive(Debug, Clone)]
pub(crate) struct Config {
    pub(crate) cast_key: KeyCode,
    pub(crate) interact_key: KeyCode,
    pub(crate) lure_enabled: bool,
    pub(crate) lure_key: KeyCode,
    pub(crate) fishing_rod_key: KeyCode,
    /// Active time, starting when the lure cast finishes.
    pub(crate) lure_duration: Duration,
    /// Delay after the lure cast completes, before normal fishing resumes.
    pub(crate) post_lure_delay: Duration,
    /// Minimum RMS level in dBFS for a splash.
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
    /// Case-insensitive substring of the playback stream's `application.name`.
    pub(crate) app_name_match: String,
}

impl Config {
    /// Reject inconsistent settings before creating a worker or a virtual keyboard.
    pub(crate) fn validate(&self) -> Result<(), &'static str> {
        if self.app_name_match.trim().is_empty() {
            return Err("Enter an app name to match the game's audio.");
        }
        if self.react_delay_min > self.react_delay_max {
            return Err("React delay: minimum must not exceed maximum.");
        }
        if self.recast_delay_min > self.recast_delay_max {
            return Err("Recast delay: minimum must not exceed maximum.");
        }
        Ok(())
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            cast_key: KeyCode::KEY_1,
            interact_key: KeyCode::KEY_H,
            lure_enabled: true,
            lure_key: KeyCode::KEY_2,
            fishing_rod_key: KeyCode::KEY_3,
            lure_duration: Duration::from_secs(600),
            post_lure_delay: Duration::from_secs(1),
            db_threshold: -24.0,
            cast_delay: Duration::from_secs(2),
            listen_timeout: Duration::from_secs(25),
            react_delay_min: Duration::from_millis(250),
            react_delay_max: Duration::from_millis(850),
            recast_delay_min: Duration::from_millis(2500),
            recast_delay_max: Duration::from_secs(3),
            detection_cooldown: Duration::from_millis(500),
            app_name_match: "World of Warcraft".to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Config;
    use std::time::Duration;

    #[test]
    fn blank_names_cannot_match_every_audio_stream() {
        for name in ["", "  \t"] {
            let config = Config {
                app_name_match: name.into(),
                ..Config::default()
            };
            assert!(config.validate().is_err());
        }
    }

    #[test]
    fn fixed_delays_are_valid_but_reversed_ranges_are_not() {
        let mut config = Config {
            react_delay_min: Duration::ZERO,
            react_delay_max: Duration::ZERO,
            recast_delay_min: Duration::from_secs(2),
            recast_delay_max: Duration::from_secs(2),
            ..Config::default()
        };
        assert!(config.validate().is_ok());
        config.react_delay_min = Duration::from_millis(1);
        assert!(config.validate().is_err());
        config.react_delay_min = Duration::ZERO;
        config.recast_delay_max = Duration::ZERO;
        assert!(config.validate().is_err());
    }
}
