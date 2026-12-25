use std::ops::RangeInclusive;
use std::time::Duration;

use evdev::KeyCode;
use serde::{Deserialize, Serialize};

use crate::keys::is_supported;

pub(crate) const DB_RANGE: RangeInclusive<f32> = -60.0..=0.0;
pub(crate) const CAST_MS: RangeInclusive<u64> = 0..=10_000;
pub(crate) const LISTEN_MS: RangeInclusive<u64> = 1_000..=120_000;
pub(crate) const REACT_MS: RangeInclusive<u64> = 0..=5_000;
pub(crate) const RECAST_MS: RangeInclusive<u64> = 0..=10_000;
pub(crate) const COOLDOWN_MS: RangeInclusive<u64> = 0..=5_000;
pub(crate) const LURE_SECS: RangeInclusive<u64> = 1..=86_400;
pub(crate) const POST_LURE_SECS: RangeInclusive<u64> = 0..=60;

/// Central configuration for the fishing bot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Config {
    pub(crate) cast_key: KeyCode,
    pub(crate) interact_key: KeyCode,
    pub(crate) lure_enabled: bool,
    pub(crate) lure_key: KeyCode,
    pub(crate) fishing_rod_key: KeyCode,
    /// Active time, starting when the lure cast finishes.
    #[serde(rename = "lure_duration_secs", with = "seconds")]
    pub(crate) lure_duration: Duration,
    /// Delay after the lure cast completes, before normal fishing resumes.
    #[serde(rename = "post_lure_delay_secs", with = "seconds")]
    pub(crate) post_lure_delay: Duration,
    /// Minimum RMS level in dBFS for a splash.
    pub(crate) db_threshold: f32,
    /// How long to wait after casting before listening (lets the cast animation/sound finish).
    #[serde(rename = "cast_delay_ms", with = "milliseconds")]
    pub(crate) cast_delay: Duration,
    /// Maximum time to wait for a splash before re-casting.
    #[serde(rename = "listen_timeout_ms", with = "milliseconds")]
    pub(crate) listen_timeout: Duration,
    /// Minimum reaction delay between detecting a splash and pressing the interact key.
    #[serde(rename = "react_delay_min_ms", with = "milliseconds")]
    pub(crate) react_delay_min: Duration,
    /// Maximum reaction delay between detecting a splash and pressing the interact key.
    #[serde(rename = "react_delay_max_ms", with = "milliseconds")]
    pub(crate) react_delay_max: Duration,
    /// Minimum delay after looting / before the next cast (covers loot window + GCD).
    #[serde(rename = "recast_delay_min_ms", with = "milliseconds")]
    pub(crate) recast_delay_min: Duration,
    /// Maximum delay after looting / before the next cast (covers loot window + GCD).
    #[serde(rename = "recast_delay_max_ms", with = "milliseconds")]
    pub(crate) recast_delay_max: Duration,
    /// Cooldown after a splash detection to ignore further spikes (prevents double-triggers).
    #[serde(rename = "detection_cooldown_ms", with = "milliseconds")]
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
        if ![
            self.cast_key,
            self.interact_key,
            self.lure_key,
            self.fishing_rod_key,
        ]
        .into_iter()
        .all(is_supported)
        {
            return Err("Choose a supported key for each action.");
        }
        if !DB_RANGE.contains(&self.db_threshold) {
            return Err("Splash threshold is outside the allowed dBFS range.");
        }
        if !valid_ms(self.cast_delay, CAST_MS) {
            return Err("Cast delay is out of range.");
        }
        if !valid_ms(self.listen_timeout, LISTEN_MS) {
            return Err("Listen timeout is out of range.");
        }
        if !valid_ms(self.react_delay_min, REACT_MS) || !valid_ms(self.react_delay_max, REACT_MS) {
            return Err("React delay is out of range.");
        }
        if !valid_ms(self.recast_delay_min, RECAST_MS)
            || !valid_ms(self.recast_delay_max, RECAST_MS)
        {
            return Err("Recast delay is out of range.");
        }
        if !valid_ms(self.detection_cooldown, COOLDOWN_MS) {
            return Err("Detection cooldown is out of range.");
        }
        if self.lure_duration.subsec_nanos() != 0
            || !LURE_SECS.contains(&self.lure_duration.as_secs())
        {
            return Err("Lure duration is out of range.");
        }
        if self.post_lure_delay.subsec_nanos() != 0
            || !POST_LURE_SECS.contains(&self.post_lure_delay.as_secs())
        {
            return Err("Post-lure delay is out of range.");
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

fn valid_ms(duration: Duration, range: RangeInclusive<u64>) -> bool {
    duration.subsec_nanos() % 1_000_000 == 0
        && u64::try_from(duration.as_millis()).is_ok_and(|ms| range.contains(&ms))
}

mod milliseconds {
    use super::*;
    use serde::{Deserializer, Serializer};

    pub(super) fn serialize<S: Serializer>(
        value: &Duration,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        let ms = u64::try_from(value.as_millis()).map_err(serde::ser::Error::custom)?;
        serializer.serialize_u64(ms)
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(de: D) -> Result<Duration, D::Error> {
        u64::deserialize(de).map(Duration::from_millis)
    }
}

mod seconds {
    use super::*;
    use serde::{Deserializer, Serializer};

    pub(super) fn serialize<S: Serializer>(
        value: &Duration,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        serializer.serialize_u64(value.as_secs())
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(de: D) -> Result<Duration, D::Error> {
        u64::deserialize(de).map(Duration::from_secs)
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
