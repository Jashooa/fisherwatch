use std::time::Duration;

use crate::config::Config;
use crate::keys::{SELECTABLE_KEYS, key_index};

// ---------------------------------------------------------------------------
// Config editor — holds the raw primitive values the egui widgets bind to.
// ---------------------------------------------------------------------------

/// Mirror of [`Config`] using primitive types that are convenient for egui's
/// `DragValue` and `ComboBox` widgets.  Converted to / from a real `Config`
/// when the bot is started.
pub(crate) struct ConfigEditor {
    pub(crate) cast_key_idx: usize,
    pub(crate) interact_key_idx: usize,
    pub(crate) lure_enabled: bool,
    pub(crate) lure_key_idx: usize,
    pub(crate) fishing_rod_key_idx: usize,
    pub(crate) lure_duration_seconds: u32,
    pub(crate) post_lure_delay_seconds: u32,
    pub(crate) db_threshold: f32,
    pub(crate) cast_delay_ms: u32,
    pub(crate) listen_timeout_ms: u32,
    pub(crate) react_delay_min_ms: u32,
    pub(crate) react_delay_max_ms: u32,
    pub(crate) recast_delay_min_ms: u32,
    pub(crate) recast_delay_max_ms: u32,
    pub(crate) detection_cooldown_ms: u32,
    pub(crate) app_name_match: String,
}

impl ConfigEditor {
    /// Populate the editor from an existing [`Config`].
    pub(crate) fn from_config(config: &Config) -> Self {
        Self {
            cast_key_idx: key_index(config.cast_key),
            interact_key_idx: key_index(config.interact_key),
            lure_enabled: config.lure_enabled,
            lure_key_idx: key_index(config.lure_key),
            fishing_rod_key_idx: key_index(config.fishing_rod_key),
            lure_duration_seconds: config.lure_duration.as_secs() as u32,
            post_lure_delay_seconds: config.post_lure_delay.as_secs() as u32,
            db_threshold: config.db_threshold,
            cast_delay_ms: config.cast_delay.as_millis() as u32,
            listen_timeout_ms: config.listen_timeout.as_millis() as u32,
            react_delay_min_ms: config.react_delay_min.as_millis() as u32,
            react_delay_max_ms: config.react_delay_max.as_millis() as u32,
            recast_delay_min_ms: config.recast_delay_min.as_millis() as u32,
            recast_delay_max_ms: config.recast_delay_max.as_millis() as u32,
            detection_cooldown_ms: config.detection_cooldown.as_millis() as u32,
            app_name_match: config.app_name_match.clone(),
        }
    }

    /// Build a [`Config`] from the current editor values.
    pub(crate) fn to_config(&self) -> Config {
        Config {
            cast_key: SELECTABLE_KEYS[self.cast_key_idx],
            interact_key: SELECTABLE_KEYS[self.interact_key_idx],
            lure_enabled: self.lure_enabled,
            lure_key: SELECTABLE_KEYS[self.lure_key_idx],
            fishing_rod_key: SELECTABLE_KEYS[self.fishing_rod_key_idx],
            lure_duration: Duration::from_secs(self.lure_duration_seconds as u64),
            post_lure_delay: Duration::from_secs(self.post_lure_delay_seconds as u64),
            db_threshold: self.db_threshold,
            cast_delay: Duration::from_millis(self.cast_delay_ms as u64),
            listen_timeout: Duration::from_millis(self.listen_timeout_ms as u64),
            react_delay_min: Duration::from_millis(self.react_delay_min_ms as u64),
            react_delay_max: Duration::from_millis(self.react_delay_max_ms as u64),
            recast_delay_min: Duration::from_millis(self.recast_delay_min_ms as u64),
            recast_delay_max: Duration::from_millis(self.recast_delay_max_ms as u64),
            detection_cooldown: Duration::from_millis(self.detection_cooldown_ms as u64),
            app_name_match: self.app_name_match.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::ConfigEditor;
    use crate::config::Config;
    use std::time::Duration;

    #[test]
    fn editor_round_trips_lure_settings() {
        let config = Config {
            lure_enabled: false,
            post_lure_delay: Duration::from_secs(17),
            ..Config::default()
        };

        let round_trip = ConfigEditor::from_config(&config).to_config();

        assert!(!round_trip.lure_enabled);
        assert_eq!(round_trip.post_lure_delay, Duration::from_secs(17));
    }
}
