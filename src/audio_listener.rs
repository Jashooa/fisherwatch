use anyhow::{Context, Result, bail};
use crossbeam_channel::{Receiver, Sender, bounded};
use pipewire as pw;
use pw::properties::properties;
use pw::spa;
use pw::types::ObjectType;
use spa::param::audio::{AudioFormat, AudioInfoRaw};
use spa::param::format::{MediaSubtype, MediaType};
use spa::param::format_utils;
use spa::pod::Pod;
use std::cell::RefCell;
use std::convert::TryInto;
use std::mem;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::config::Config;

/// A message sent from the PipeWire process callback to the main fishing thread.
enum AudioEvent {
    /// A volume spike was detected; carries the measured dB value.
    SplashDetected(f32),
}

/// Listens directly to a PipeWire node (identified by `application.name`) and
/// detects volume spikes above a configured dB threshold.
///
/// Internally spawns a dedicated PipeWire thread that:
///   1. Enumerates the graph via the Registry to find WoW's audio output node.
///   2. Creates a capture Stream targeting that node (via `TARGET_OBJECT`).
///   3. Computes RMS dB in the real-time `process` callback and sends
///      an [`AudioEvent`] over a crossbeam channel when the threshold is
///      exceeded.
pub(crate) struct AudioListener {
    /// Receiving end — the fishing loop reads from here.
    rx: Receiver<AudioEvent>,
    /// Keep the PipeWire thread alive for the lifetime of the listener.
    /// The thread runs `mainloop.run()` which blocks until quit is signalled.
    _pw_thread: std::thread::JoinHandle<()>,
    /// Sender used to signal the PipeWire mainloop to quit.  Fires on drop
    /// so the PW thread is cleaned up when the listener is no longer needed.
    quit_tx: pw::channel::Sender<()>,
}

// ---------------------------------------------------------------------------
// Data carried inside the PipeWire stream's `process` callback.
// ---------------------------------------------------------------------------

/// User-data attached to the PipeWire stream.  The `process` callback receives
/// a `&mut` reference to this, so we can update `last_trigger` without a Mutex.
struct StreamData {
    /// Negotiated audio format — updated by the `param_changed` callback once
    /// PipeWire tells us the actual channel count / sample rate.
    format: AudioInfoRaw,
    /// Channel to send splash events to the main thread.
    tx: Sender<AudioEvent>,
    /// RMS threshold (dB) above which we consider a "splash".
    db_threshold: f32,
    /// Minimum time between successive detections (prevents double-triggers).
    cooldown: Duration,
    /// Timestamp of the last detection; `None` until the first eligible one.
    last_trigger: Option<Instant>,
}

// ---------------------------------------------------------------------------
// Public API
// ---------------------------------------------------------------------------

impl AudioListener {
    /// Create a new listener.  Blocks until the WoW node is found in PipeWire
    /// and the capture stream is connected, or returns an error.
    ///
    /// The `stop` flag is checked periodically so the caller can abort the
    /// (potentially long) wait for the target audio node to appear.
    pub(crate) fn new(config: &Config, stop: &AtomicBool) -> Result<Self> {
        let (tx, rx) = bounded(16);
        let db_threshold = config.db_threshold;
        let cooldown = config.detection_cooldown;
        let app_name = config.app_name_match.clone();

        // One-shot channel so the PW thread can tell us it's ready (or failed).
        let (ready_tx, ready_rx) = crossbeam_channel::bounded::<Result<String, String>>(1);

        // Cross-thread channel integrated with the PW mainloop.  Sending a
        // message on `quit_tx` wakes the mainloop and triggers `quit()`.
        let (quit_tx, quit_rx) = pw::channel::channel::<()>();

        let handle = std::thread::Builder::new()
            .name("pipewire".into())
            .spawn(move || {
                // If `run_pipewire` returns an Err *before* it has sent on
                // `ready_tx`, forward the error so `new()` doesn't hang.
                let ready_tx_fallback = ready_tx.clone();
                if let Err(e) =
                    run_pipewire(&app_name, db_threshold, cooldown, tx, ready_tx, quit_rx)
                {
                    let _ = ready_tx_fallback.send(Err(format!("{:#}", e)));
                }
            })
            .context("Failed to spawn PipeWire thread")?;

        // Poll until the PW thread either finds WoW + starts streaming,
        // reports an error, or the stop flag is set.
        loop {
            if stop.load(Ordering::Relaxed) {
                // Tell the PW mainloop to shut down so the thread exits cleanly.
                let _ = quit_tx.send(());
                bail!("Stopped while waiting for audio node");
            }

            match ready_rx.recv_timeout(Duration::from_millis(200)) {
                Ok(Ok(node_info)) => {
                    log::info!("[audio] Capture stream ready: {}", node_info);
                    break;
                }
                Ok(Err(msg)) => bail!("PipeWire setup failed: {}", msg),
                Err(crossbeam_channel::RecvTimeoutError::Timeout) => {
                    // Not ready yet — loop around and re-check the stop flag.
                    continue;
                }
                Err(crossbeam_channel::RecvTimeoutError::Disconnected) => {
                    bail!("PipeWire thread exited before signalling readiness");
                }
            }
        }

        Ok(Self {
            rx,
            _pw_thread: handle,
            quit_tx,
        })
    }

    /// Block until a splash is detected **or** `timeout` elapses.
    /// Returns the detected dB value on success.
    pub(crate) fn wait_for_splash(&self, timeout: Duration) -> Result<f32> {
        match self.rx.recv_timeout(timeout) {
            Ok(AudioEvent::SplashDetected(db)) => Ok(db),
            Err(crossbeam_channel::RecvTimeoutError::Timeout) => {
                bail!(
                    "Timed out waiting for splash ({:.0}s)",
                    timeout.as_secs_f64()
                )
            }
            Err(crossbeam_channel::RecvTimeoutError::Disconnected) => {
                bail!("Audio stream disconnected unexpectedly")
            }
        }
    }

    /// Drain any pending splash events.  Call this between cast cycles so that
    /// stale detections (e.g. from the cast sound itself) don't immediately
    /// trigger a catch.
    pub(crate) fn drain(&self) {
        while self.rx.try_recv().is_ok() {}
    }
}

impl Drop for AudioListener {
    fn drop(&mut self) {
        // Signal the PipeWire mainloop to quit so its thread can exit cleanly.
        let _ = self.quit_tx.send(());
    }
}

// ---------------------------------------------------------------------------
// PipeWire thread entry-point
// ---------------------------------------------------------------------------

/// Coordinator for the PipeWire thread.  Sets up the shared mainloop,
/// context, core, and registry, attaches the quit channel, then delegates
/// to [`discover_node`] (Phase 1) and [`run_capture_stream`] (Phase 2).
fn run_pipewire(
    app_name_match: &str,
    db_threshold: f32,
    cooldown: Duration,
    tx: Sender<AudioEvent>,
    ready_tx: crossbeam_channel::Sender<Result<String, String>>,
    quit_rx: pw::channel::Receiver<()>,
) -> Result<()> {
    let mainloop =
        pw::main_loop::MainLoopRc::new(None).context("Failed to create PipeWire MainLoop")?;
    let context = pw::context::ContextRc::new(&mainloop, None)
        .context("Failed to create PipeWire Context")?;
    let core = context
        .connect_rc(None)
        .context("Failed to connect to PipeWire daemon")?;
    let registry = core
        .get_registry_rc()
        .context("Failed to get PipeWire Registry")?;

    // Attach the quit receiver to the mainloop.  This lives for the full
    // duration of run_pipewire, covering both phases, so either phase can be
    // interrupted by the stop button or AudioListener::drop.
    let _quit_listener = quit_rx.attach(mainloop.loop_(), {
        let ml = mainloop.clone();
        move |()| ml.quit()
    });

    let (serial, display) = discover_node(&mainloop, &registry, app_name_match)?;
    run_capture_stream(
        &core,
        &mainloop,
        serial,
        display,
        tx,
        db_threshold,
        cooldown,
        ready_tx,
    )?;

    Ok(())
}

/// Phase 1 — Enumerate the PipeWire graph via the Registry to find the first
/// `Node` whose `application.name` property contains `app_name_match`
/// (case-insensitive).
///
/// Blocks on `mainloop.run()` until a matching node is found (at which point
/// the registry callback calls `mainloop.quit()`), or until the quit channel
/// fires.  Returns `(object_serial, human_readable_display_info)` on success,
/// or an error if the mainloop exited without finding a match.
///
/// The registry listener is dropped before returning, so it cannot fire again
/// and interrupt the Phase 2 capture mainloop.
fn discover_node(
    mainloop: &pw::main_loop::MainLoopRc,
    registry: &pw::registry::RegistryRc,
    app_name_match: &str,
) -> Result<(String, String)> {
    // `target_serial` and `target_display` are populated by the registry
    // listener when it spots a matching node.  They live in Rc<RefCell<>>
    // because the listener closure and the code after `mainloop.run()` both
    // need access, and everything is single-threaded on the PW thread.
    let target_serial: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
    let target_display: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));

    let match_lower = app_name_match.to_lowercase();

    // Clones moved into the registry closure.
    let ts = target_serial.clone();
    let td = target_display.clone();
    let ml = mainloop.clone();

    // The listener fires once for every object already in the graph, and then
    // again whenever a new object appears.  So if WoW isn't running yet we
    // just wait until it starts.
    let _registry_listener = registry
        .add_listener_local()
        .global(move |global| {
            // We only care about Node objects.
            if global.type_ != ObjectType::Node {
                return;
            }

            let Some(props) = &global.props else {
                return;
            };

            // Check the application.name property (case-insensitive substring match).
            let app = props.get("application.name").unwrap_or("");
            if !app.to_lowercase().contains(&match_lower) {
                return;
            }

            // If we already found one, skip duplicates (WoW may have several
            // streams; we just use the first).
            if ts.borrow().is_some() {
                return;
            }

            let serial = props.get("object.serial").unwrap_or("").to_string();
            let node_name = props.get("node.name").unwrap_or("unknown");

            log::info!(
                "[audio] Found matching node: id={}, serial={}, node.name='{}', application.name='{}'",
                global.id, serial, node_name, app
            );

            *td.borrow_mut() = Some(format!(
                "app='{}', node='{}', serial={}",
                app, node_name, serial
            ));
            *ts.borrow_mut() = Some(serial);

            // We have what we need — break out of the phase-1 main-loop.
            ml.quit();
        })
        .register();

    log::info!(
        "[audio] Searching for PipeWire node with application.name containing '{}'...",
        app_name_match
    );

    // Blocks until the registry callback calls `ml.quit()`, or the quit
    // channel fires (e.g. because the stop button was pressed).
    mainloop.run();

    // Grab the results.  If the mainloop was quit via the quit channel rather
    // than the registry callback, `target_serial` will be None and we bail.
    let serial = target_serial
        .borrow()
        .clone()
        .context("PipeWire main-loop exited without finding a matching node")?;
    let display = target_display
        .borrow()
        .clone()
        .unwrap_or_else(|| "unknown".into());

    // `_registry_listener` is dropped here — we don't need it during phase 2
    // and leaving it active would call `ml.quit()` again if another WoW node
    // appears, which would interrupt the capture main-loop.
    Ok((serial, display))
}

/// Phase 2 — Create an audio capture `Stream` targeting `serial`, negotiate
/// F32LE format, and block on the mainloop until the quit channel fires.
///
/// Sends `Ok(display)` on `ready_tx` once the stream is connected, signalling
/// to [`AudioListener::new`] that capture is underway.  The `process` callback
/// (which runs on PipeWire's RT thread) computes RMS dB per buffer and posts
/// an [`AudioEvent`] to the fishing loop whenever the threshold is exceeded.
fn run_capture_stream(
    core: &pw::core::CoreRc,
    mainloop: &pw::main_loop::MainLoopRc,
    serial: String,
    display: String,
    tx: Sender<AudioEvent>,
    db_threshold: f32,
    cooldown: Duration,
    ready_tx: crossbeam_channel::Sender<Result<String, String>>,
) -> Result<()> {
    // Stream properties tell PipeWire what kind of stream we are and which
    // node to connect to.
    let mut props = properties! {
        *pw::keys::MEDIA_TYPE     => "Audio",
        *pw::keys::MEDIA_CATEGORY => "Capture",
        *pw::keys::MEDIA_ROLE     => "Game",
    };

    // TARGET_OBJECT tells PipeWire to link our capture stream's input ports
    // directly to WoW's output ports.  The audio is "tapped" — WoW still
    // plays through the speakers, but we also receive a copy of its samples.
    props.insert(*pw::keys::TARGET_OBJECT, serial);

    let stream = pw::stream::StreamBox::new(core, "fisherwatch", props)
        .context("Failed to create PipeWire stream")?;

    // User-data that lives inside the stream and is passed to every callback.
    let stream_data = StreamData {
        format: AudioInfoRaw::new(),
        tx,
        db_threshold,
        cooldown,
        // Allow the very first detection to fire immediately.
        last_trigger: None,
    };

    let _stream_listener = stream
        .add_local_listener_with_user_data(stream_data)
        // ----- param_changed: called when PipeWire negotiates the audio format -----
        .param_changed(|_, user_data, id, param| {
            // Ignore anything that isn't a Format param.
            let Some(param) = param else {
                return;
            };
            if id != spa::param::ParamType::Format.as_raw() {
                return;
            }

            // Make sure the negotiated format is raw audio (not compressed).
            let (media_type, media_subtype) = match format_utils::parse_format(param) {
                Ok(v) => v,
                Err(_) => return,
            };
            if media_type != MediaType::Audio || media_subtype != MediaSubtype::Raw {
                return;
            }

            // Parse the concrete format (channels, rate, sample type).
            user_data
                .format
                .parse(param)
                .expect("Failed to parse negotiated AudioInfoRaw");

            log::info!(
                "[audio] Negotiated format: rate={}, channels={}",
                user_data.format.rate(),
                user_data.format.channels()
            );
        })
        // ----- process: called on PipeWire's RT thread for every audio buffer -----
        .process(|stream, user_data| {
            // Dequeue the next buffer from PipeWire.
            let Some(mut buffer) = stream.dequeue_buffer() else {
                return;
            };

            let datas = buffer.datas_mut();
            if datas.is_empty() {
                return;
            }

            let data = &mut datas[0];
            let n_channels = user_data.format.channels() as usize;
            if n_channels == 0 {
                return;
            }

            let chunk = data.chunk();
            let offset = chunk.offset() as usize;
            let size = chunk.size() as usize;

            let Some(bytes) = data.data() else {
                return;
            };

            // The SPA chunk points at the valid bytes inside its mapped buffer.
            let db = compute_rms_db(bytes, n_channels, offset, size);
            // Threshold + cooldown check.
            //
            // Because the `process` callback gives us `&mut StreamData` we
            // can update `last_trigger` directly — no Mutex needed.
            if db >= user_data.db_threshold {
                let now = Instant::now();
                let cooldown_elapsed = user_data
                    .last_trigger
                    .map_or(true, |last| now.duration_since(last) >= user_data.cooldown);
                if cooldown_elapsed {
                    user_data.last_trigger = Some(now);
                    // Non-blocking send.  If the channel is full we silently
                    // drop — the fishing loop will catch the next one.
                    let _ = user_data.tx.try_send(AudioEvent::SplashDetected(db));
                }
            }
        })
        .register()
        .context("Failed to register stream listener")?;

    // -----------------------------------------------------------------------
    // Format negotiation.
    //
    // We build a SPA "pod" that tells PipeWire we accept F32LE audio.
    // Leaving channels and rate at zero lets PipeWire use whatever the
    // source node (WoW) is already using — no resampling needed.
    // -----------------------------------------------------------------------
    let mut audio_info = AudioInfoRaw::new();
    audio_info.set_format(AudioFormat::F32LE);

    let obj = spa::pod::Object {
        type_: spa::utils::SpaTypes::ObjectParamFormat.as_raw(),
        id: spa::param::ParamType::EnumFormat.as_raw(),
        properties: audio_info.into(),
    };

    let values: Vec<u8> = spa::pod::serialize::PodSerializer::serialize(
        std::io::Cursor::new(Vec::new()),
        &spa::pod::Value::Object(obj),
    )
    .expect("Failed to serialize audio format pod")
    .0
    .into_inner();

    let mut params = [Pod::from_bytes(&values).expect("Invalid pod bytes")];

    // Connect the stream.
    //
    //  - Direction::Input  → we are *receiving* (capturing) audio.
    //  - AUTOCONNECT       → let PipeWire/WirePlumber wire us up.
    //  - MAP_BUFFERS       → mmap the buffers so `data.data()` works.
    //  - RT_PROCESS        → run the `process` callback on the RT thread.
    stream
        .connect(
            spa::utils::Direction::Input,
            None,
            pw::stream::StreamFlags::AUTOCONNECT
                | pw::stream::StreamFlags::MAP_BUFFERS
                | pw::stream::StreamFlags::RT_PROCESS,
            &mut params,
        )
        .context("Failed to connect PipeWire capture stream")?;

    // Signal the main thread that we're up and running.
    let _ = ready_tx.send(Ok(display));

    // Block until the quit channel fires (via AudioListener::drop or an
    // explicit stop).  The `process` callback fires on the RT thread;
    // everything else on this thread is idle.
    mainloop.run();

    Ok(())
}

// ---------------------------------------------------------------------------
// Signal processing
// ---------------------------------------------------------------------------

/// Interpret the selected byte range as tightly-packed F32LE interleaved
/// audio, compute RMS power across every channel, and return decibels relative
/// to full scale (dBFS).
///
/// Averaging channel powers rather than mixing channel amplitudes preserves
/// stereo signals that are out of phase. Invalid ranges, silence, and buffers
/// without a complete frame return `-∞`.
fn compute_rms_db(bytes: &[u8], n_channels: usize, offset: usize, size: usize) -> f32 {
    if n_channels == 0 {
        return -f32::INFINITY;
    }

    let Some(end) = offset.checked_add(size) else {
        return -f32::INFINITY;
    };
    let Some(chunk) = bytes.get(offset..end) else {
        return -f32::INFINITY;
    };

    let n_samples = chunk.len() / mem::size_of::<f32>();
    let n_frames = n_samples / n_channels;
    if n_frames == 0 {
        return -f32::INFINITY;
    }

    let n_complete_samples = n_frames * n_channels;
    let mut sum_sq: f64 = 0.0;
    for sample_idx in 0..n_complete_samples {
        let byte_off = sample_idx * mem::size_of::<f32>();
        let sample = f32::from_le_bytes(
            chunk[byte_off..byte_off + mem::size_of::<f32>()]
                .try_into()
                .expect("slice length mismatch"),
        );
        sum_sq += (sample as f64) * (sample as f64);
    }

    let rms = (sum_sq / n_complete_samples as f64).sqrt() as f32;
    if rms > 0.0 {
        20.0 * rms.log10()
    } else {
        -f32::INFINITY
    }
}

#[cfg(test)]
mod tests {
    use super::compute_rms_db;

    fn samples_to_bytes(samples: &[f32]) -> Vec<u8> {
        samples
            .iter()
            .flat_map(|sample| sample.to_le_bytes())
            .collect()
    }

    #[test]
    fn rms_db_is_relative_to_full_scale() {
        let bytes = samples_to_bytes(&[0.5, 0.5, 0.5, 0.5]);
        let db = compute_rms_db(&bytes, 1, 0, bytes.len());

        assert!((db - -6.0206).abs() < 0.001);
    }

    #[test]
    fn stereo_power_does_not_cancel_out_of_phase_channels() {
        let bytes = samples_to_bytes(&[0.5, -0.5, 0.5, -0.5]);
        let db = compute_rms_db(&bytes, 2, 0, bytes.len());

        assert!((db - -6.0206).abs() < 0.001);
    }

    #[test]
    fn stereo_rms_averages_channel_power() {
        let bytes = samples_to_bytes(&[1.0, 0.0]);
        let db = compute_rms_db(&bytes, 2, 0, bytes.len());

        assert!((db - -3.0103).abs() < 0.001);
    }

    #[test]
    fn configured_minus_24_db_threshold_separates_sample_levels() {
        let above = samples_to_bytes(&[10.0_f32.powf(-23.0 / 20.0)]);
        let below = samples_to_bytes(&[10.0_f32.powf(-25.0 / 20.0)]);

        assert!(compute_rms_db(&above, 1, 0, above.len()) >= -24.0);
        assert!(compute_rms_db(&below, 1, 0, below.len()) < -24.0);
    }

    #[test]
    fn buffer_range_honors_chunk_offset_and_size() {
        let bytes = samples_to_bytes(&[1.0, 0.25, 0.25, 1.0]);
        let db = compute_rms_db(&bytes, 1, 4, 8);

        assert!((db - -12.0412).abs() < 0.001);
        assert_eq!(compute_rms_db(&bytes, 1, 12, 8), -f32::INFINITY);
    }

    #[test]
    fn silent_or_incomplete_frames_do_not_trigger() {
        let silence = samples_to_bytes(&[0.0, 0.0]);
        assert_eq!(
            compute_rms_db(&silence, 1, 0, silence.len()),
            -f32::INFINITY
        );

        let incomplete_stereo_frame = samples_to_bytes(&[0.5, 0.5, 0.5]);

        let db = compute_rms_db(
            &incomplete_stereo_frame,
            2,
            0,
            incomplete_stereo_frame.len(),
        );
        assert!((db - -6.0206).abs() < 0.001);
    }
}
