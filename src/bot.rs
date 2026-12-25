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
struct SessionState {
    stop: AtomicBool,
    ready: AtomicBool,
    lure: LureTimer,
}

/// A session must finish and join before another can use the same state.
#[derive(Default)]
pub(crate) struct Bot {
    worker: Option<JoinHandle<()>>,
    state: Arc<SessionState>,
}

impl Bot {
    pub(crate) fn start(&mut self, config: &Config) -> Result<()> {
        ensure!(self.worker.is_none(), "A fishing session is already active");
        config.validate().map_err(anyhow::Error::msg)?;
        let config = config.clone();
        self.state.stop.store(false, Ordering::Relaxed);
        self.state.ready.store(false, Ordering::Relaxed);
        let state = Arc::clone(&self.state);
        let handle = thread::Builder::new()
            .name("bot".into())
            .spawn(move || {
                if let Err(error) = run(&config, &state) {
                    log::error!("Bot error: {error:#}");
                }
                log::info!("Bot stopped");
            })
            .context("Cannot start the fishing worker")?;
        self.worker = Some(handle);
        Ok(())
    }

    pub(crate) fn stop(&self) {
        self.state.stop.store(true, Ordering::Relaxed);
    }

    pub(crate) fn status(&mut self) -> Status {
        let Some(worker) = &self.worker else {
            return Status::Stopped;
        };
        if worker.is_finished() {
            self.join();
            Status::Stopped
        } else if self.state.stop.load(Ordering::Relaxed) {
            Status::Stopping
        } else if self.state.ready.load(Ordering::Relaxed) {
            Status::Running
        } else {
            Status::WaitingForAudio
        }
    }

    fn join(&mut self) {
        let Some(worker) = self.worker.take() else {
            return;
        };
        if worker.join().is_err() {
            log::error!("Fishing worker panicked; see terminal output");
        }
    }
}

impl Drop for Bot {
    fn drop(&mut self) {
        self.stop();
        self.join();
    }
}

fn run(config: &Config, state: &SessionState) -> Result<()> {
    log::info!(
        "Splash threshold: {:.1} dBFS, listen timeout: {:.1}s",
        config.db_threshold,
        config.listen_timeout.as_secs_f64()
    );
    audio_listener::with_capture(config, &state.stop, |audio| {
        let keyboard = VirtualKeyboard::new(config)
            .context("Cannot create the virtual keyboard; check /dev/uinput permissions")?;
        state.ready.store(true, Ordering::Relaxed);
        fishing::run(&mut Game { keyboard, audio }, config, &state.lure)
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
