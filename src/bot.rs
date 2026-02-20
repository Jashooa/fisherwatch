use crate::audio_listener::AudioListener;
use crate::config::Config;
use crate::virtual_keyboard::VirtualKeyboard;
use rand::Rng;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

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

impl BotHandle {
    /// Spawn the bot thread with the given config and return a handle.
    pub(crate) fn spawn(config: Config) -> Self {
        let stop_flag = Arc::new(AtomicBool::new(false));
        let stop = stop_flag.clone();

        let handle = thread::Builder::new()
            .name("bot".into())
            .spawn(move || run(config, stop))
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
fn run(config: Config, stop: Arc<AtomicBool>) {
    if let Err(e) = run_inner(&config, &stop) {
        log::error!("Bot error: {:#}", e);
    }
    log::info!("Bot stopped");
}

// ---------------------------------------------------------------------------
// Core loop
// ---------------------------------------------------------------------------

fn run_inner(config: &Config, stop: &AtomicBool) -> anyhow::Result<()> {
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
