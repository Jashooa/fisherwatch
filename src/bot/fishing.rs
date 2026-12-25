use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow::Result;
use evdev::KeyCode;
use rand::Rng;

use crate::audio_listener::ListenResult;
use crate::config::Config;

const STARTUP_DELAY: Duration = Duration::from_secs(5);
const LURE_CAST_TIME: Duration = Duration::from_secs(5);

/// Input and waits return `false` on Stop. A device or stream failure is an
/// error, never a reason to recast.
pub(super) trait Actions {
    fn tap(&mut self, key: KeyCode) -> Result<bool>;
    fn wait(&mut self, duration: Duration) -> Result<bool>;
    fn listen(&mut self, timeout: Duration) -> Result<ListenResult>;
}

#[derive(Default)]
pub(super) struct LureTimer {
    completed_at: Mutex<Option<Instant>>,
}

impl LureTimer {
    fn completion(&self) -> Option<Instant> {
        *self.completed_at.lock().expect("lure timer poisoned")
    }

    fn due(&self, now: Instant, duration: Duration) -> bool {
        self.completion()
            .is_none_or(|last| now.saturating_duration_since(last) >= duration)
    }

    fn apply_if_due(&self, game: &mut impl Actions, config: &Config) -> Result<bool> {
        if !config.lure_enabled || !self.due(Instant::now(), config.lure_duration) {
            return Ok(true);
        }
        log::info!("Applying lure...");
        if !game.tap(config.lure_key)? || !game.tap(config.fishing_rod_key)? {
            return Ok(false);
        }

        // The game keeps casting if the user stops the bot during the wait.
        let completion = Instant::now() + LURE_CAST_TIME;
        *self.completed_at.lock().expect("lure timer poisoned") = Some(completion);
        if !game.wait(LURE_CAST_TIME)? {
            return Ok(false);
        }
        log::info!("Lure applied for {}s", config.lure_duration.as_secs());
        if config.post_lure_delay.is_zero() {
            return Ok(true);
        }
        log::info!(
            "Waiting {}s before fishing...",
            config.post_lure_delay.as_secs()
        );
        game.wait(config.post_lure_delay)
    }
}

pub(super) fn run(game: &mut impl Actions, config: &Config, lure: &LureTimer) -> Result<()> {
    log::info!(
        "Audio ready. Focus the game; fishing starts in {}s...",
        STARTUP_DELAY.as_secs()
    );
    if !game.wait(STARTUP_DELAY)? {
        return Ok(());
    }

    while lure.apply_if_due(game, config)? {
        log::info!("Casting...");
        if !game.tap(config.cast_key)? || !game.wait(config.cast_delay)? {
            break;
        }
        log::info!("Listening for splash...");
        let start = Instant::now();
        match game.listen(config.listen_timeout)? {
            ListenResult::Stopped => break,
            ListenResult::Timeout { peak } => {
                log::warn!("No splash detected (peak {peak:.1} dBFS); recasting...");
            }
            ListenResult::Splash(db) => {
                let reaction =
                    rand::rng().random_range(config.react_delay_min..=config.react_delay_max);
                log::info!(
                    "Splash detected! ({db:.1} dBFS after {:.1}s); reacting in {} ms",
                    start.elapsed().as_secs_f64(),
                    reaction.as_millis()
                );
                if !game.wait(reaction)? || !game.tap(config.interact_key)? {
                    break;
                }
            }
        }
        let recast = rand::rng().random_range(config.recast_delay_min..=config.recast_delay_max);
        log::info!("Waiting {:.1}s before next cast...", recast.as_secs_f64());
        if !game.wait(recast)? {
            break;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
