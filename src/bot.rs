mod fishing;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};
use evdev::KeyCode;

use crate::audio_listener::{self, AudioListener, ListenResult, Meter};
use crate::config::Config;
use crate::virtual_keyboard::VirtualKeyboard;
use fishing::Actions;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    Fishing,
    Monitor,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Status {
    Stopped,
    WaitingForAudio,
    Running,
    Stopping,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Phase {
    #[default]
    Idle,
    Starting,
    ApplyingLure,
    Casting,
    Listening,
    Reacting,
    Recasting,
    Monitoring,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AudioStatus {
    Idle,
    Searching,
    Connected,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum KeyboardStatus {
    Available,
    Unavailable,
    Active,
    Failed,
}

pub(crate) struct Snapshot {
    pub(crate) status: Status,
    pub(crate) mode: Option<Mode>,
    pub(crate) phase: Phase,
    pub(crate) audio: AudioStatus,
    pub(crate) keyboard: KeyboardStatus,
    pub(crate) level_db: Option<f32>,
    pub(crate) casts: u32,
    pub(crate) splashes: u32,
    pub(crate) timeouts: u32,
    pub(crate) lure_completed_at: Option<Instant>,
    pub(crate) error: Option<Arc<str>>,
}

#[derive(Default, Clone, Copy)]
struct Progress {
    phase: Phase,
    keyboard_failed: bool,
    lure_completed_at: Option<Instant>,
    casts: u32,
    splashes: u32,
    timeouts: u32,
}

impl Progress {
    fn begin(&mut self, mode: Mode) {
        self.phase = Phase::Idle;
        self.keyboard_failed = false;
        if mode == Mode::Fishing {
            self.casts = 0;
            self.splashes = 0;
            self.timeouts = 0;
        }
    }
}

#[derive(Default)]
struct SessionState {
    stop: AtomicBool,
    meter: Arc<Meter>,
    progress: Mutex<Progress>,
}

impl SessionState {
    fn progress(&self) -> MutexGuard<'_, Progress> {
        self.progress.lock().expect("session progress poisoned")
    }
}

/// A session must finish and join before another can use the same state.
#[derive(Default)]
pub(crate) struct Bot {
    worker: Option<(Mode, JoinHandle<Result<()>>)>,
    state: Arc<SessionState>,
    error: Option<Arc<str>>,
    probe: Option<(Instant, KeyboardStatus)>,
}

impl Bot {
    pub(crate) fn start(&mut self, config: &Config, mode: Mode) -> Result<()> {
        ensure!(self.worker.is_none(), "A session is already active");
        config.validate().map_err(anyhow::Error::msg)?;
        let config = config.clone();
        self.state.stop.store(false, Ordering::Relaxed);
        self.state.meter.take();
        // Publish the reset before the worker can change phase, but only if
        // spawning succeeds. Monitoring must never erase fishing statistics.
        let mut progress = self.state.progress();
        let state = Arc::clone(&self.state);
        let handle = thread::Builder::new()
            .name("bot".into())
            .spawn(move || run(&config, mode, &state))
            .context("Cannot start the session worker")?;
        progress.begin(mode);
        self.error = None;
        self.worker = Some((mode, handle));
        Ok(())
    }

    pub(crate) fn stop(&self) {
        self.state.stop.store(true, Ordering::Relaxed);
    }

    pub(crate) fn snapshot(&mut self) -> Snapshot {
        if self
            .worker
            .as_ref()
            .is_some_and(|(_, worker)| worker.is_finished())
        {
            self.join();
        }
        let mode = self.worker.as_ref().map(|(mode, _)| *mode);
        let progress = *self.state.progress();
        let phase = if mode.is_some() {
            progress.phase
        } else {
            Phase::Idle
        };
        let audio = if mode.is_none() {
            if self.error.is_some() && !progress.keyboard_failed {
                AudioStatus::Failed
            } else {
                AudioStatus::Idle
            }
        } else if phase == Phase::Idle {
            AudioStatus::Searching
        } else {
            AudioStatus::Connected
        };
        let status = if mode.is_none() {
            Status::Stopped
        } else if self.state.stop.load(Ordering::Relaxed) {
            Status::Stopping
        } else if audio == AudioStatus::Connected {
            Status::Running
        } else {
            Status::WaitingForAudio
        };
        let keyboard = if progress.keyboard_failed {
            KeyboardStatus::Failed
        } else if mode == Some(Mode::Fishing) && audio == AudioStatus::Connected {
            KeyboardStatus::Active
        } else {
            self.keyboard_probe()
        };
        Snapshot {
            status,
            mode,
            phase,
            audio,
            keyboard,
            level_db: if audio == AudioStatus::Connected {
                self.state.meter.take()
            } else {
                None
            },
            casts: progress.casts,
            splashes: progress.splashes,
            timeouts: progress.timeouts,
            lure_completed_at: progress.lure_completed_at,
            error: self.error.clone(),
        }
    }

    fn keyboard_probe(&mut self) -> KeyboardStatus {
        if let Some((at, status)) = self.probe {
            if at.elapsed() < Duration::from_secs(1) {
                return status;
            }
        }
        let status = if VirtualKeyboard::available() {
            KeyboardStatus::Available
        } else {
            KeyboardStatus::Unavailable
        };
        self.probe = Some((Instant::now(), status));
        status
    }

    fn join(&mut self) {
        let Some((mode, worker)) = self.worker.take() else {
            return;
        };
        let result = worker
            .join()
            .unwrap_or_else(|_| Err(anyhow::anyhow!("Worker panicked; see terminal output")));
        if let Err(error) = result {
            log::error!("{mode:?} error: {error:#}");
            self.error = Some(format!("{error:#}").into());
        }
        log::info!(target: "fisherwatch::phase", "{mode:?} stopped");
    }
}

impl Drop for Bot {
    fn drop(&mut self) {
        self.stop();
        self.join();
    }
}

fn run(config: &Config, mode: Mode, state: &SessionState) -> Result<()> {
    audio_listener::with_capture(
        config,
        &state.stop,
        Arc::clone(&state.meter),
        |audio| match mode {
            Mode::Monitor => {
                state.progress().phase = Phase::Monitoring;
                log::info!(target: "fisherwatch::phase", "Monitoring game audio without keyboard input");
                audio.monitor()
            }
            Mode::Fishing => {
                log::info!(
                    "Splash threshold: {:.1} dBFS, listen timeout: {:.1}s",
                    config.db_threshold,
                    config.listen_timeout.as_secs_f64()
                );
                let keyboard = VirtualKeyboard::new(config)
                    .inspect_err(|_| state.progress().keyboard_failed = true)
                    .context("Cannot create the virtual keyboard; check /dev/uinput permissions")?;
                fishing::run(
                    &mut Game {
                        keyboard,
                        audio,
                        state,
                    },
                    config,
                    state,
                )
            }
        },
    )
}

struct Game<'a> {
    keyboard: VirtualKeyboard,
    audio: &'a AudioListener<'a>,
    state: &'a SessionState,
}

impl Actions for Game<'_> {
    fn tap(&mut self, key: KeyCode) -> Result<bool> {
        if !self.audio.active()? {
            return Ok(false);
        }
        self.keyboard
            .tap(key)
            .inspect_err(|_| self.state.progress().keyboard_failed = true)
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
