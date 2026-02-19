use crate::audio_listener::AudioListener;
use crate::config::Config;
use crate::virtual_keyboard::VirtualKeyboard;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

/// Entry-point for the bot thread.
///
/// Sets up the virtual keyboard and PipeWire audio listener, then runs the
/// cast → listen → catch loop until `stop` is set to `true` or an
/// unrecoverable error occurs.  All output goes through the `log` crate so
/// the GUI's channel logger picks it up automatically.
pub fn run(config: Config, stop: Arc<AtomicBool>) {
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

    log::info!("Fishing loop started");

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
                let react = config.react_delay();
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
        let recast = config.recast_delay();
        log::info!("Waiting {:.1}s before next cast...", recast.as_secs_f64());
        if !interruptible_sleep(recast, stop) {
            break;
        }
    }

    Ok(())
}

// ---------------------------------------------------------------------------
// Interruptible helpers
// ---------------------------------------------------------------------------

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
