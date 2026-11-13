use crate::audio_listener::AudioListener;
use crate::config::Config;
use crate::virtual_keyboard::VirtualKeyboard;
use rand::Rng;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const LURE_CAST_DELAY: Duration = Duration::from_secs(5);

// ---------------------------------------------------------------------------
// BotHandle — public API for spawning / stopping the bot thread
// ---------------------------------------------------------------------------

/// A small wrapper around the spawned bot thread.
///
/// Keeps ownership of the [`std::thread::JoinHandle`] and the
/// [`AtomicBool`] stop flag so callers (e.g. the GUI) don't have to deal
/// with raw threading primitives directly.
pub(crate) struct BotHandle {
    handle: thread::JoinHandle<()>,
    stop_flag: Arc<AtomicBool>,
}

/// Tracks the last lure completion time across bot sessions.
#[derive(Default)]
pub(crate) struct LureSchedule {
    last_applied: Mutex<Option<Instant>>,
}

impl LureSchedule {
    fn is_due_at(&self, now: Instant, duration: Duration) -> bool {
        let last_applied = *self
            .last_applied
            .lock()
            .expect("lure schedule mutex poisoned");
        match last_applied {
            None => true,
            Some(last) => now.saturating_duration_since(last) >= duration,
        }
    }

    fn record_completion_at(&self, completed_at: Instant) {
        *self
            .last_applied
            .lock()
            .expect("lure schedule mutex poisoned") = Some(completed_at);
    }
}

impl BotHandle {
    /// Spawn the bot thread with the given config and return a handle.
    pub(crate) fn spawn(config: Config, lure_schedule: Arc<LureSchedule>) -> Self {
        let stop_flag = Arc::new(AtomicBool::new(false));
        let stop = stop_flag.clone();

        let handle = thread::Builder::new()
            .name("bot".into())
            .spawn(move || run(config, stop, lure_schedule))
            .expect("failed to spawn bot thread");

        BotHandle { handle, stop_flag }
    }

    /// Signal the bot thread to stop.  The thread will notice within ~100 ms
    /// and wind down gracefully.  Use [`is_finished`](Self::is_finished) or
    /// [`join`](Self::join) to wait for it to actually exit.
    pub(crate) fn stop(&self) {
        self.stop_flag.store(true, Ordering::Relaxed);
    }

    /// Check whether the underlying thread has finished executing.
    pub(crate) fn is_finished(&self) -> bool {
        self.handle.is_finished()
    }

    /// Block until the bot thread exits, consuming the handle.
    /// Any panic in the bot thread is silently discarded (it will already
    /// have been logged to stderr).
    pub(crate) fn join(self) {
        let _ = self.handle.join();
    }
}

// ---------------------------------------------------------------------------
// Bot thread entry-point (crate-private — callers use BotHandle::spawn)
// ---------------------------------------------------------------------------

/// Entry-point for the bot thread.
///
/// Sets up the virtual keyboard and PipeWire audio listener, then runs the
/// cast → listen → catch loop until `stop` is set to `true` or an
/// unrecoverable error occurs.  All output goes through the `log` crate so
/// the GUI's channel logger picks it up automatically.
fn run(config: Config, stop: Arc<AtomicBool>, lure_schedule: Arc<LureSchedule>) {
    if let Err(e) = run_inner(&config, &stop, &lure_schedule) {
        log::error!("Bot error: {:#}", e);
    }
    log::info!("Bot stopped");
}

// ---------------------------------------------------------------------------
// Core loop
// ---------------------------------------------------------------------------

fn run_inner(
    config: &Config,
    stop: &AtomicBool,
    lure_schedule: &LureSchedule,
) -> anyhow::Result<()> {
    log::info!(
        "Cast key: {:?}, Interact key: {:?}",
        config.cast_key,
        config.interact_key
    );
    log::info!(
        "dB threshold: {:.1}, listen timeout: {:.1}s",
        config.db_threshold,
        config.listen_timeout.as_secs_f64()
    );

    // --- Initialise hardware ---

    log::info!("Creating virtual keyboard...");
    let mut keyboard = VirtualKeyboard::new(config)?;

    log::info!("Connecting to PipeWire audio...");
    let listener = AudioListener::new(config, stop)?;

    let startup_delay = Duration::from_secs(5);
    log::info!(
        "Fishing loop starting in {:.0}s...",
        startup_delay.as_secs_f64()
    );

    if !interruptible_sleep(startup_delay, stop) {
        return Ok(()); // give the user a moment to switch to WoW before we start
    }

    while !stop.load(Ordering::Relaxed) {
        if !apply_lure_if_due(&mut keyboard, config, lure_schedule, stop)? {
            break;
        }
        // === CAST ==========================================================
        log::info!("Casting...");
        keyboard.tap(config.cast_key)?;

        // Wait for the cast animation / sound to finish before we start
        // listening, otherwise the cast sound itself can false-trigger.
        if !interruptible_sleep(config.cast_delay, stop) {
            break;
        }

        // Throw away any splash events that arrived during the cast delay
        // (e.g. from the casting sound effect itself).
        listener.drain();

        // === LISTEN ========================================================
        log::info!(
            "Listening for splash (timeout: {:.0}s)...",
            config.listen_timeout.as_secs_f64()
        );
        let listen_start = Instant::now();

        match wait_for_splash_interruptible(&listener, config.listen_timeout, stop) {
            // Splash detected → react and catch.
            Some(db) => {
                let elapsed = listen_start.elapsed();
                log::info!(
                    "Splash detected! ({:.1} dB after {:.1}s)",
                    db,
                    elapsed.as_secs_f64()
                );

                // Random human-like delay before pressing the interact key.
                let react = random_delay(config.react_delay_min, config.react_delay_max);
                log::info!("Reacting in {:.0}ms...", react.as_millis());
                if !interruptible_sleep(react, stop) {
                    break;
                }

                // === CATCH =================================================
                log::info!("Pressing interact key to catch fish!");
                keyboard.tap(config.interact_key)?;
            }

            // Stop was requested mid-listen.
            None if stop.load(Ordering::Relaxed) => break,

            // Genuine timeout — no splash heard.
            None => {
                log::warn!("No splash detected — recasting...");
            }
        }

        // === RECAST DELAY ==================================================
        let recast = random_delay(config.recast_delay_min, config.recast_delay_max);
        log::info!("Waiting {:.1}s before next cast...", recast.as_secs_f64());
        if !interruptible_sleep(recast, stop) {
            break;
        }
    }

    Ok(())
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// Apply the lure when enabled and either never used or its configured duration
/// has elapsed. The post-lure delay is separate from the five-second lure cast.
fn apply_lure_if_due(
    keyboard: &mut VirtualKeyboard,
    config: &Config,
    lure_schedule: &LureSchedule,
    stop: &AtomicBool,
) -> anyhow::Result<bool> {
    apply_lure_if_due_with(
        config,
        lure_schedule,
        stop,
        |key| keyboard.tap(key),
        interruptible_sleep,
        Instant::now,
    )
}

fn apply_lure_if_due_with(
    config: &Config,
    lure_schedule: &LureSchedule,
    stop: &AtomicBool,
    mut tap_key: impl FnMut(evdev::KeyCode) -> anyhow::Result<()>,
    mut sleep: impl FnMut(Duration, &AtomicBool) -> bool,
    mut now: impl FnMut() -> Instant,
) -> anyhow::Result<bool> {
    if !config.lure_enabled || !lure_schedule.is_due_at(now(), config.lure_duration) {
        return Ok(true);
    }

    log::info!("Applying lure...");
    tap_key(config.lure_key)?;
    tap_key(config.fishing_rod_key)?;

    // Start the refresh timer at the expected end of the lure cast, excluding
    // the configurable pause before the normal fishing cast.
    let completion_time = now() + LURE_CAST_DELAY;
    lure_schedule.record_completion_at(completion_time);
    log::info!(
        "Waiting {:.0}s for the lure cast to complete...",
        LURE_CAST_DELAY.as_secs_f64()
    );
    if !sleep(LURE_CAST_DELAY, stop) {
        return Ok(false);
    }

    log::info!(
        "Lure applied; it will be refreshed after {:.0}s.",
        config.lure_duration.as_secs_f64()
    );
    if !config.post_lure_delay.is_zero() {
        log::info!(
            "Waiting {:.0}s before normal fishing resumes...",
            config.post_lure_delay.as_secs_f64()
        );
        if !sleep(config.post_lure_delay, stop) {
            return Ok(false);
        }
    }

    Ok(true)
}

/// Return a random [`Duration`] uniformly sampled between `min` and `max`.
///
/// Keeping the random sampling here (rather than on [`Config`]) means
/// `Config` stays a plain, deterministic data type that is easy to test.
fn random_delay(min: Duration, max: Duration) -> Duration {
    let min_ms = min.as_millis() as u64;
    let max_ms = max.as_millis() as u64;
    Duration::from_millis(rand::rng().random_range(min_ms..=max_ms))
}

/// Sleep for `duration`, but check `stop` every 100 ms so the bot can be
/// halted promptly.
///
/// Returns `true` if the full sleep completed, `false` if interrupted.
fn interruptible_sleep(duration: Duration, stop: &AtomicBool) -> bool {
    let deadline = Instant::now() + duration;
    loop {
        if stop.load(Ordering::Relaxed) {
            return false;
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return true;
        }
        // Sleep in small chunks so we notice the stop flag quickly.
        thread::sleep(remaining.min(Duration::from_millis(100)));
    }
}

/// Poll `listener.wait_for_splash` with short (500 ms) timeouts, checking the
/// stop flag between polls so the bot can be halted without waiting for the
/// full listen timeout to elapse.
///
/// Returns `Some(db)` if a splash was detected, `None` on timeout or stop.
fn wait_for_splash_interruptible(
    listener: &AudioListener,
    timeout: Duration,
    stop: &AtomicBool,
) -> Option<f32> {
    let deadline = Instant::now() + timeout;
    loop {
        if stop.load(Ordering::Relaxed) {
            return None;
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return None;
        }
        // Use a short poll so we can re-check the stop flag between attempts.
        let poll = remaining.min(Duration::from_millis(500));
        match listener.wait_for_splash(poll) {
            Ok(db) => return Some(db),
            Err(_) => continue, // timed-out on this poll — try again
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{LURE_CAST_DELAY, LureSchedule, apply_lure_if_due_with};
    use crate::config::Config;
    use std::cell::Cell;
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;
    use std::time::{Duration, Instant};

    #[test]
    fn lure_timer_persists_between_sessions_and_expires_at_duration() {
        let schedule = Arc::new(LureSchedule::default());
        let applied_at = Instant::now() + LURE_CAST_DELAY;
        let duration = Duration::from_secs(600);

        assert!(schedule.is_due_at(applied_at, duration));
        schedule.record_completion_at(applied_at);
        assert!(!schedule.is_due_at(
            applied_at - Duration::from_millis(1),
            Duration::from_millis(1)
        ));

        let next_session_schedule = Arc::clone(&schedule);
        assert!(
            !next_session_schedule
                .is_due_at(applied_at + duration - Duration::from_secs(1), duration)
        );
        assert!(next_session_schedule.is_due_at(applied_at + duration, duration));
    }
    #[test]
    fn disabled_lure_skips_keys_and_waits_without_resetting_timer() {
        let schedule = LureSchedule::default();
        let retained_completion = Instant::now() - Duration::from_secs(60);
        schedule.record_completion_at(retained_completion);
        let config = Config {
            lure_enabled: false,
            lure_duration: Duration::from_secs(1),
            ..Config::default()
        };
        let stop = AtomicBool::new(false);
        let mut pressed = Vec::new();
        let mut waits = Vec::new();

        assert!(schedule.is_due_at(Instant::now(), config.lure_duration));
        let continue_fishing = apply_lure_if_due_with(
            &config,
            &schedule,
            &stop,
            |key| {
                pressed.push(key);
                Ok(())
            },
            |duration, _| {
                waits.push(duration);
                true
            },
            Instant::now,
        )
        .unwrap();

        assert!(continue_fishing);
        assert!(pressed.is_empty());
        assert!(waits.is_empty());
        assert_eq!(
            *schedule.last_applied.lock().unwrap(),
            Some(retained_completion)
        );
        assert!(schedule.is_due_at(Instant::now(), config.lure_duration));
    }

    #[test]
    fn lure_cast_and_post_lure_delays_are_separate_and_interruptible() {
        let schedule = LureSchedule::default();
        let started_at = Instant::now();
        let clock = Cell::new(started_at);
        let config = Config {
            lure_duration: Duration::from_secs(30),
            post_lure_delay: Duration::from_secs(12),
            ..Config::default()
        };
        let stop = AtomicBool::new(false);
        let mut pressed = Vec::new();
        let mut waits = Vec::new();

        let continue_fishing = apply_lure_if_due_with(
            &config,
            &schedule,
            &stop,
            |key| {
                pressed.push(key);
                Ok(())
            },
            |duration, _| {
                waits.push(duration);
                if duration == LURE_CAST_DELAY {
                    clock.set(clock.get() + duration);
                    true
                } else {
                    let completion = schedule.last_applied.lock().unwrap().unwrap();
                    assert_eq!(completion, started_at + LURE_CAST_DELAY);
                    assert_eq!(clock.get(), completion);
                    assert!(!schedule.is_due_at(
                        completion + config.lure_duration - Duration::from_nanos(1),
                        config.lure_duration
                    ));
                    assert!(
                        schedule.is_due_at(completion + config.lure_duration, config.lure_duration)
                    );
                    clock.set(clock.get() + duration / 2);
                    false
                }
            },
            || clock.get(),
        )
        .unwrap();

        assert!(!continue_fishing);
        assert_eq!(pressed, vec![config.lure_key, config.fishing_rod_key]);
        assert_eq!(waits, vec![LURE_CAST_DELAY, config.post_lure_delay]);
        assert_eq!(
            clock.get(),
            started_at + LURE_CAST_DELAY + config.post_lure_delay / 2
        );
    }
}
