mod fishing;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use evdev::KeyCode;

use crate::audio_listener::{self, AudioListener, ListenResult};
use crate::config::Config;
use crate::virtual_keyboard::VirtualKeyboard;
use fishing::{Actions, LureTimer};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Status {
    Stopped,
    WaitingForAudio,
    Running,
    Stopping,
}

#[derive(Default)]
struct Signals {
    stop: AtomicBool,
    ready: AtomicBool,
}

struct Worker {
    signals: Arc<Signals>,
    handle: JoinHandle<LureTimer>,
}

/// There is only one writer of the lure timer. The worker returns it when
/// joined, before the next session can start.
#[derive(Default)]
pub(crate) struct Bot {
    worker: Option<Worker>,
    lure: LureTimer,
}

impl Bot {
    pub(crate) fn start(&mut self, config: &Config) -> Result<()> {
        ensure!(self.worker.is_none(), "A fishing session is already active");
        config.validate().map_err(anyhow::Error::msg)?;
        let config = config.clone();
        let mut lure = self.lure;
        let signals = Arc::new(Signals::default());
        let thread_signals = Arc::clone(&signals);
        let handle = thread::Builder::new()
            .name("bot".into())
            .spawn(move || {
                if let Err(error) = run(&config, &thread_signals, &mut lure) {
                    log::error!("Bot error: {error:#}");
                }
                log::info!("Bot stopped");
                lure
            })
            .context("Cannot start the fishing worker")?;
        self.worker = Some(Worker { signals, handle });
        Ok(())
    }

    pub(crate) fn stop(&self) {
        if let Some(worker) = &self.worker {
            worker.signals.stop.store(true, Ordering::Relaxed);
        }
    }

    pub(crate) fn status(&mut self) -> Status {
        let Some(worker) = &self.worker else {
            return Status::Stopped;
        };
        if worker.handle.is_finished() {
            self.join();
            Status::Stopped
        } else if worker.signals.stop.load(Ordering::Relaxed) {
            Status::Stopping
        } else if worker.signals.ready.load(Ordering::Relaxed) {
            Status::Running
        } else {
            Status::WaitingForAudio
        }
    }

    fn join(&mut self) {
        if let Some(worker) = self.worker.take() {
            match worker.handle.join() {
                Ok(lure) => self.lure = lure,
                Err(_) => log::error!("Fishing worker panicked; see terminal output"),
            }
        }
    }
}

impl Drop for Bot {
    fn drop(&mut self) {
        self.stop();
        self.join();
    }
}

fn run(config: &Config, signals: &Signals, lure: &mut LureTimer) -> Result<()> {
    log::info!(
        "Splash threshold: {:.1} dBFS, listen timeout: {:.1}s",
        config.db_threshold,
        config.listen_timeout.as_secs_f64()
    );
    let keyboard = VirtualKeyboard::new(config)
        .context("Cannot create the virtual keyboard; check /dev/uinput permissions")?;
    audio_listener::with_capture(config, &signals.stop, |audio| {
        signals.ready.store(true, Ordering::Relaxed);
        fishing::run(&mut Game { keyboard, audio }, config, lure)
    })
}

struct Game<'a> {
    keyboard: VirtualKeyboard,
    audio: &'a AudioListener<'a>,
}

impl Actions for Game<'_> {
    fn tap(&mut self, key: KeyCode) -> Result<bool> {
        if !self.audio.active()? {
            return Ok(false);
        }
        self.keyboard
            .tap(key)
            .with_context(|| format!("Cannot tap {key:?}"))?;
        Ok(true)
    }

    fn wait(&mut self, duration: Duration) -> Result<bool> {
        self.audio.wait(duration)
    }

    fn listen(&mut self, timeout: Duration) -> Result<ListenResult> {
        self.audio.listen(timeout)
    }
}
