mod capture;
mod dispatch;
mod signal;

use std::cell::{Cell, OnceCell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use pipewire as pw;
use pw::loop_::LoopRc;
use pw::types::ObjectType;

use crate::config::Config;
use dispatch::{Dispatch, Wake};
use signal::{Detector, Window};

const STREAM_START_TIMEOUT: Duration = Duration::from_secs(10);
const STALL_TIMEOUT: Duration = Duration::from_secs(3);

/// One peak per dashboard frame. NaN is reserved for an empty interval;
/// negative infinity is a valid measurement of digital silence.
pub(crate) struct Meter(AtomicU32);

impl Default for Meter {
    fn default() -> Self {
        Self(AtomicU32::new(f32::NAN.to_bits()))
    }
}

impl Meter {
    fn observe(&self, db: f32) {
        let _ = self
            .0
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |bits| {
                let peak = f32::from_bits(bits);
                (peak.is_nan() || db > peak).then_some(db.to_bits())
            });
    }

    pub(crate) fn take(&self) -> Option<f32> {
        let db = f32::from_bits(self.0.swap(f32::NAN.to_bits(), Ordering::Relaxed));
        (!db.is_nan()).then_some(db)
    }
}

fn stalled(last: Option<Instant>, now: Instant) -> bool {
    last.is_some_and(|last| now.saturating_duration_since(last) >= STALL_TIMEOUT)
}

struct Target {
    id: u32,
    serial: u64,
}

struct Events {
    target: OnceCell<Target>,
    last_frame: Cell<Option<Instant>>,
    meter: Arc<Meter>,
    failure: Cell<Option<anyhow::Error>>,
    detector: RefCell<Detector>,
}

impl Events {
    fn new(config: &Config, meter: Arc<Meter>) -> Self {
        Self {
            target: OnceCell::new(),
            last_frame: Cell::new(None),
            meter,
            failure: Cell::new(None),
            detector: RefCell::new(Detector::new(
                config.db_threshold,
                config.detection_cooldown,
            )),
        }
    }

    fn receive(&self, db: f32, now: Instant) {
        // Dispatch checks the same deadline immediately after processing. Do
        // not let a late frame reset that clock or reach the splash detector.
        if stalled(self.last_frame.get(), now) {
            return;
        }
        self.last_frame.set(Some(now));
        self.meter.observe(db);
        self.detector.borrow_mut().observe(db, now);
    }

    fn fail(&self, error: anyhow::Error) {
        self.failure.set(Some(error));
    }
}

pub(crate) struct AudioListener<'a> {
    dispatch: Dispatch<'a>,
    stream: &'a pw::stream::Stream,
}

impl Drop for AudioListener<'_> {
    fn drop(&mut self) {
        // Stop the producer before Dispatch releases loop ownership. On older
        // versions leave() can flush pending invokes, so keep the stream alive.
        if let Err(error) = self.stream.disconnect() {
            log::error!("Cannot disconnect capture: {error}");
        }
    }
}

pub(crate) enum ListenResult {
    Splash(f32),
    Timeout { peak: f32 },
    Stopped,
}

/// Keep the stream, all its listeners and the session on the same worker.
/// Each listener drops before its source, including on cancellation or error.
pub(crate) fn with_capture(
    config: &Config,
    stop: &AtomicBool,
    meter: Arc<Meter>,
    session: impl FnOnce(&AudioListener<'_>) -> Result<()>,
) -> Result<()> {
    let event_loop = LoopRc::new(None).context("Cannot create PipeWire loop")?;
    let events = Rc::new(Events::new(config, meter));
    let dispatch = Dispatch::new(event_loop.clone(), Rc::clone(&events), stop);
    let context = pw::context::ContextRc::new(&event_loop, None)?;
    let core = context
        .connect_rc(None)
        .context("Cannot connect to PipeWire")?;
    let _errors = core
        .add_listener_local()
        .error({
            let events = Rc::clone(&events);
            move |_, _, _, reason| events.fail(anyhow!("PipeWire error: {reason}"))
        })
        .register();
    let registry = core.get_registry_rc()?;
    let _nodes = watch_playback(&registry, &events, config.app_name_match.trim());
    if dispatch.wait_until(None, || events.target.get().is_some())? == Wake::Stopped {
        return Ok(());
    }
    let target = events
        .target
        .get()
        .context("Missing PipeWire playback node")?;
    let stream = capture::create_stream(&core, target.serial)?;
    let _callbacks = capture::subscribe(&stream, Rc::clone(&events))?;
    let audio = AudioListener {
        dispatch,
        stream: &stream,
    };
    capture::connect(&stream)?;
    let deadline = Instant::now() + STREAM_START_TIMEOUT;
    match audio
        .dispatch
        .wait_until(Some(deadline), || events.last_frame.get().is_some())?
    {
        Wake::Ready => session(&audio),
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
    pub(crate) fn monitor(&self) -> Result<()> {
        self.dispatch.wait_until(None, || false)?;
        Ok(())
    }

    /// Dispatch pending node removals before emitting input, including between
    /// the lure and rod taps, which have no intervening wait.
    pub(crate) fn active(&self) -> Result<bool> {
        self.dispatch.active()
    }

    pub(crate) fn wait(&self, duration: Duration) -> Result<bool> {
        Ok(self
            .dispatch
            .wait_until(Some(Instant::now() + duration), || false)?
            == Wake::Timeout)
    }

    pub(crate) fn listen(&self, duration: Duration) -> Result<ListenResult> {
        // Even at zero cast delay, process any pending capture wakeup and
        // return buffers queued during the key hold before arming detection.
        if !self.active()? {
            return Ok(ListenResult::Stopped);
        }
        while self.stream.dequeue_buffer().is_some() {}
        let deadline = Instant::now() + duration;
        let detector = &self.dispatch.events.detector;
        detector.borrow_mut().start(deadline);
        let wake = self
            .dispatch
            .wait_until(Some(deadline), || !detector.borrow().listening())?;
        let window = detector.borrow_mut().finish();
        if wake == Wake::Stopped {
            return Ok(ListenResult::Stopped);
        }
        match window {
            Window::Splash(db) => Ok(ListenResult::Splash(db)),
            Window::Listening {
                peak: Some(peak), ..
            } => Ok(ListenResult::Timeout { peak }),
            _ => bail!("No valid audio frames received while listening; check the playback stream"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_peak_resets_and_distinguishes_silence_from_missing_audio() {
        let meter = Meter::default();
        assert_eq!(meter.take(), None);
        for db in [-30.0, -10.0, -28.0, f32::NEG_INFINITY] {
            meter.observe(db);
        }
        assert_eq!(meter.take(), Some(-10.0));
        meter.observe(f32::NEG_INFINITY);
        assert_eq!(meter.take(), Some(f32::NEG_INFINITY));
        assert_eq!(meter.take(), None);
    }

    #[test]
    fn watchdog_only_applies_after_the_first_frame() {
        let last = Instant::now();
        let deadline = last + STALL_TIMEOUT;
        assert!(!stalled(None, deadline));
        assert!(!stalled(Some(last), deadline - Duration::from_nanos(1)));
        assert!(stalled(Some(last), deadline));
        assert!(!stalled(Some(deadline), deadline));
    }

    #[test]
    fn resumed_audio_cannot_hide_a_stall_or_trigger_a_catch() {
        let events = Events::new(&Config::default(), Arc::default());
        let first = Instant::now();
        events.receive(-42.0, first);
        let deadline = first + STALL_TIMEOUT;
        events
            .detector
            .borrow_mut()
            .start(deadline + Duration::from_secs(1));
        events.receive(-8.0, deadline);
        events.receive(-5.0, deadline + Duration::from_millis(10));
        assert!(stalled(events.last_frame.get(), deadline));
        assert!(events.detector.borrow().listening());
        assert_eq!(events.meter.take(), Some(-42.0));
    }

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
