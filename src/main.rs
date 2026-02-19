mod audio_listener;
mod config;
mod virtual_keyboard;

use anyhow::Result;
use config::Config;
use std::{
    thread::sleep,
    time::{Duration, Instant},
};

use audio_listener::AudioListener;
use virtual_keyboard::VirtualKeyboard;

fn main() -> Result<()> {
    let config = Config::default();

    println!("[fish_watch] Starting fishing bot");
    println!("[fish_watch] Config: {:?}", config);
    println!(
        "[fish_watch] Cast key: {:?}, Interact key: {:?}",
        config.cast_key, config.interact_key
    );
    println!(
        "[fish_watch] dB threshold: {:.1}, timeout: {:?}",
        config.db_threshold, config.listen_timeout
    );

    let mut keyboard = VirtualKeyboard::new(&config)?;
    let listener = AudioListener::new(&config)?;

    // Give the system a moment to register the virtual device
    println!("[fish_watch] Waiting for virtual keyboard to register...");
    sleep(Duration::from_secs(2));

    println!("[fish_watch] Starting fishing loop (Ctrl+C to stop)");
    println!();

    loop {
        // === CAST ===
        println!("[fish_watch] Casting...");
        keyboard.tap(config.cast_key)?;

        // Wait for the cast animation to finish before listening
        println!(
            "[fish_watch] Waiting {:.1}s for cast animation...",
            config.cast_delay.as_secs_f64()
        );
        sleep(config.cast_delay);

        // Drain any stale splash events that may have fired during the cast
        // animation (e.g. from the casting sound itself).
        listener.drain();

        // === LISTEN ===
        println!(
            "[fish_watch] Listening for splash (timeout: {:.0}s)...",
            config.listen_timeout.as_secs_f64()
        );
        let listen_start = Instant::now();

        match listener.wait_for_splash(config.listen_timeout) {
            Ok(detected_db) => {
                let elapsed = listen_start.elapsed();
                println!(
                    "[fish_watch] Splash detected! ({:.1} dB after {:.1}s)",
                    detected_db,
                    elapsed.as_secs_f64()
                );

                // Small random-ish delay before interacting to seem more human
                let react_delay = config.react_delay();
                println!(
                    "[fish_watch] Reacting in {:.0}ms...",
                    react_delay.as_millis()
                );
                sleep(react_delay);

                // === CATCH ===
                println!("[fish_watch] Pressing interact key to catch fish!");
                keyboard.tap(config.interact_key)?;
            }
            Err(e) => {
                println!("[fish_watch] No splash detected: {}", e);
                println!("[fish_watch] Recasting...");
            }
        }

        // Wait before next cast cycle (loot delay / GCD)
        let recast_delay = config.recast_delay();
        println!(
            "[fish_watch] Waiting {:.1}s before next cast...",
            recast_delay.as_secs_f64()
        );
        sleep(recast_delay);
        println!();
    }
}
