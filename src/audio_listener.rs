mod capture;
mod signal;

use std::cell::{Cell, OnceCell, RefCell};
use std::io;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use pipewire as pw;
use pw::loop_::LoopRc;
use pw::types::ObjectType;

use crate::config::Config;
use signal::{Detector, Window};

const STOP_INTERVAL: Duration = Duration::from_millis(100);
const STREAM_START_TIMEOUT: Duration = Duration::from_secs(10);

struct Target {
    id: u32,
    serial: u64,
}

struct Events {
    target: OnceCell<Target>,
    ready: Cell<bool>,
    failure: Cell<Option<anyhow::Error>>,
    detector: RefCell<Detector>,
}

impl Events {
    fn fail(&self, error: anyhow::Error) {
        self.failure.set(Some(error));
    }
}

pub(crate) struct AudioListener<'a> {
    event_loop: LoopRc,
    events: Rc<Events>,
    stop: &'a AtomicBool,
}

#[derive(PartialEq)]
enum Wake {
    Ready,
    Timeout,
    Stopped,
}

pub(crate) enum ListenResult {
    Splash(f32),
    Timeout { peak: f32 },
    Stopped,
}

/// Keep the stream, all its listeners and the fishing loop on the same worker.
/// Each listener drops before its source, including on cancellation or error.
pub(crate) fn with_capture(
    config: &Config,
    stop: &AtomicBool,
    fish: impl FnOnce(&AudioListener<'_>) -> Result<()>,
) -> Result<()> {
    let event_loop = LoopRc::new(None).context("Cannot create PipeWire loop")?;
    let context = pw::context::ContextRc::new(&event_loop, None)?;
    let core = context
        .connect_rc(None)
        .context("Cannot connect to PipeWire")?;
    let events = Rc::new(Events {
        target: OnceCell::new(),
        ready: Cell::new(false),
        failure: Cell::new(None),
        detector: RefCell::new(Detector::new(
            config.db_threshold,
            config.detection_cooldown,
        )),
    });
    let audio = AudioListener {
        event_loop,
        events: Rc::clone(&events),
        stop,
    };
    let _errors = core
        .add_listener_local()
        .error({
            let events = Rc::clone(&events);
            move |_, _, _, reason| events.fail(anyhow!("PipeWire error: {reason}"))
        })
        .register();
    let registry = core.get_registry_rc()?;
    let _nodes = watch_playback(&registry, &events, config.app_name_match.trim());
    if audio.wait_until(None, || events.target.get().is_some())? == Wake::Stopped {
        return Ok(());
    }
    let target = events
        .target
        .get()
        .context("Missing PipeWire playback node")?;
    let stream = capture::create_stream(&core, target.serial)?;
    let _callbacks = capture::subscribe(&stream, Rc::clone(&events))?;
    capture::connect(&stream)?;
    match audio.wait_until(Some(STREAM_START_TIMEOUT), || events.ready.get())? {
        Wake::Ready => fish(&audio),
        Wake::Stopped => Ok(()),
        Wake::Timeout => bail!(
            "No audio buffers from the selected playback stream. Check the game audio and WirePlumber."
        ),
    }
}

fn watch_playback(
    registry: &pw::registry::Registry,
    events: &Rc<Events>,
    name: &str,
) -> pw::registry::Listener {
    log::info!("Waiting for PipeWire playback from '{name}'...");
    let needle = name.to_lowercase();
    let added = Rc::clone(events);
    let removed = Rc::clone(events);
    registry
        .add_listener_local()
        .global(move |global| {
            if global.type_ != ObjectType::Node || added.target.get().is_some() {
                return;
            }
            let Some(props) = global.props else { return };
            let Some(app) = props.get("application.name") else {
                return;
            };
            if !matches_playback(props.get("media.class"), app, &needle) {
                return;
            }
            let Some(serial) = props
                .get("object.serial")
                .and_then(|value| value.parse().ok())
            else {
                added.fail(anyhow!(
                    "Missing or invalid serial for playback from '{app}'"
                ));
                return;
            };
            log::info!("Found playback from '{app}' (serial {serial})");
            let _ = added.target.set(Target {
                id: global.id,
                serial,
            });
        })
        .global_remove(move |id| {
            if removed.target.get().is_some_and(|target| target.id == id) {
                removed.fail(anyhow!("The selected playback stream disappeared"));
            }
        })
        .register()
}

fn matches_playback(class: Option<&str>, app: &str, needle: &str) -> bool {
    class == Some("Stream/Output/Audio") && app.to_lowercase().contains(needle)
}

impl AudioListener<'_> {
    /// Dispatch pending node removals before emitting input, including between
    /// the lure and rod taps, which have no intervening wait.
    pub(crate) fn active(&self) -> Result<bool> {
        self.dispatch(Duration::ZERO)?;
        Ok(!self.stop.load(Ordering::Relaxed))
    }

    pub(crate) fn wait(&self, duration: Duration) -> Result<bool> {
        Ok(self.wait_until(Some(duration), || false)? == Wake::Timeout)
    }

    pub(crate) fn listen(&self, duration: Duration) -> Result<ListenResult> {
        let detector = &self.events.detector;
        detector.borrow_mut().start();
        let wake = self.wait_until(Some(duration), || !detector.borrow().listening())?;
        let window = detector.borrow_mut().finish();
        if wake == Wake::Stopped {
            return Ok(ListenResult::Stopped);
        }
        match window {
            Window::Splash(db) => Ok(ListenResult::Splash(db)),
            Window::Listening { peak: Some(peak) } => Ok(ListenResult::Timeout { peak }),
            _ => bail!("No valid audio frames received while listening; check the playback stream"),
        }
    }

    fn wait_until(&self, timeout: Option<Duration>, ready: impl Fn() -> bool) -> Result<Wake> {
        let deadline = timeout.map(|duration| Instant::now() + duration);
        loop {
            if self.stop.load(Ordering::Relaxed) {
                return Ok(Wake::Stopped);
            }
            if ready() {
                return Ok(Wake::Ready);
            }
            let mut interval = STOP_INTERVAL;
            if let Some(deadline) = deadline {
                let remaining = deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    return Ok(Wake::Timeout);
                }
                // PipeWire rounds down to whole milliseconds. Avoid busy polling
                // for the final fraction of a millisecond.
                interval = remaining.clamp(Duration::from_millis(1), STOP_INTERVAL);
            }
            self.dispatch(interval)?;
        }
    }

    fn dispatch(&self, interval: Duration) -> Result<()> {
        let status = self.event_loop.iterate(interval);
        if let Some(error) = self.events.failure.take() {
            return Err(error);
        }
        if status < 0 {
            let error = io::Error::from_raw_os_error(-status);
            if error.kind() != io::ErrorKind::Interrupted {
                return Err(error).context("PipeWire event loop failed");
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::matches_playback;

    #[test]
    fn only_matching_audio_playback_is_eligible() {
        let matches = |class| matches_playback(class, "Game Client", "client");
        assert!(matches(Some("Stream/Output/Audio")));
        assert!(!matches(Some("Stream/Input/Audio")));
        assert!(!matches(Some("Stream/Output/Video")));
        assert!(!matches(None));
        assert!(!matches_playback(
            Some("Stream/Output/Audio"),
            "Other",
            "client"
        ));
    }
}
