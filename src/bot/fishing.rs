use super::{Phase, SessionState};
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

impl SessionState {
    fn due(&self, now: Instant, duration: Duration) -> bool {
        self.progress()
            .lure_completed_at
            .is_none_or(|last| now.saturating_duration_since(last) >= duration)
    }

    fn apply_if_due(&self, game: &mut impl Actions, config: &Config) -> Result<bool> {
        if !config.lure_enabled || !self.due(Instant::now(), config.lure_duration) {
            return Ok(true);
        }
        self.progress().phase = Phase::ApplyingLure;
        log::info!(target: "fisherwatch::phase", "Applying lure...");
        if !game.tap(config.lure_key)? || !game.tap(config.fishing_rod_key)? {
            return Ok(false);
        }

        // The game keeps casting if the user stops the bot during the wait.
        let completion = Instant::now() + LURE_CAST_TIME;
        self.progress().lure_completed_at = Some(completion);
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

pub(super) fn run(game: &mut impl Actions, config: &Config, state: &SessionState) -> Result<()> {
    state.progress().phase = Phase::Starting;
    log::info!(target: "fisherwatch::phase",
        "Audio ready. Focus the game; fishing starts in {}s...",
        STARTUP_DELAY.as_secs()
    );
    if !game.wait(STARTUP_DELAY)? {
        return Ok(());
    }

    while state.apply_if_due(game, config)? {
        state.progress().phase = Phase::Casting;
        log::info!(target: "fisherwatch::phase", "Casting...");
        if !game.tap(config.cast_key)? {
            break;
        }
        state.progress().casts += 1;
        if !game.wait(config.cast_delay)? {
            break;
        }
        state.progress().phase = Phase::Listening;
        log::info!(target: "fisherwatch::phase", "Listening for splash...");
        let start = Instant::now();
        match game.listen(config.listen_timeout)? {
            ListenResult::Stopped => break,
            ListenResult::Timeout { peak } => {
                state.progress().timeouts += 1;
                log::warn!("No splash detected (peak {peak:.1} dBFS); recasting...");
            }
            ListenResult::Splash(db) => {
                {
                    let mut progress = state.progress();
                    progress.splashes += 1;
                    progress.phase = Phase::Reacting;
                }
                let reaction =
                    rand::rng().random_range(config.react_delay_min..=config.react_delay_max);
                log::info!(target: "fisherwatch::splash",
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
        state.progress().phase = Phase::Recasting;
        log::info!(target: "fisherwatch::phase", "Waiting {:.1}s before next cast...", recast.as_secs_f64());
        if !game.wait(recast)? {
            break;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
