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
use std::time::{Duration, Instant};

use crate::config::Config;

/// A message sent from the PipeWire process callback to the main fishing thread.
pub enum AudioEvent {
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
///      [`AudioEvent::SplashDetected`] over a crossbeam channel when the
///      threshold is exceeded.
pub struct AudioListener {
    /// Receiving end — the fishing loop reads from here.
    rx: Receiver<AudioEvent>,
    /// Keep the PipeWire thread alive for the lifetime of the listener.
    /// The thread runs `mainloop.run()` which blocks until the process exits.
    _pw_thread: std::thread::JoinHandle<()>,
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
    /// Timestamp of the last detection we sent.
    last_trigger: Instant,
}

// ---------------------------------------------------------------------------
// Public API
// ---------------------------------------------------------------------------

impl AudioListener {
    /// Create a new listener.  Blocks until the WoW node is found in PipeWire
    /// and the capture stream is connected, or returns an error.
    pub fn new(config: &Config) -> Result<Self> {
        let (tx, rx) = bounded(16);
        let db_threshold = config.db_threshold;
        let cooldown = config.detection_cooldown;
        let app_name = config.app_name_match.clone();

        // One-shot channel so the PW thread can tell us it's ready (or failed).
        let (ready_tx, ready_rx) = std::sync::mpsc::sync_channel::<Result<String, String>>(1);

        let handle = std::thread::Builder::new()
            .name("pipewire".into())
            .spawn(move || {
                // If `run_pipewire` returns an Err *before* it has sent on
                // `ready_tx`, forward the error so `new()` doesn't hang.
                let ready_tx_fallback = ready_tx.clone();
                if let Err(e) = run_pipewire(&app_name, db_threshold, cooldown, tx, ready_tx) {
                    let _ = ready_tx_fallback.send(Err(format!("{:#}", e)));
                }
            })
            .context("Failed to spawn PipeWire thread")?;

        // Block until the PW thread either finds WoW + starts streaming, or errors.
        match ready_rx.recv() {
            Ok(Ok(node_info)) => {
                println!("[audio] Capture stream ready: {}", node_info);
            }
            Ok(Err(msg)) => bail!("PipeWire setup failed: {}", msg),
            Err(_) => bail!("PipeWire thread exited before signalling readiness"),
        }

        Ok(Self {
            rx,
            _pw_thread: handle,
        })
    }

    /// Block until a splash is detected **or** `timeout` elapses.
    /// Returns the detected dB value on success.
    pub fn wait_for_splash(&self, timeout: Duration) -> Result<f32> {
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
    pub fn drain(&self) {
        while self.rx.try_recv().is_ok() {}
    }
}

// ---------------------------------------------------------------------------
// PipeWire thread entry-point
// ---------------------------------------------------------------------------

/// Runs on a dedicated thread.  Two phases:
///
/// **Phase 1 – Discovery**
///   Enumerate the PipeWire graph via the Registry.  For every `Node` whose
///   `application.name` property contains `app_name_match` (case-insensitive),
///   grab its `object.serial` and quit the main-loop to proceed.
///
/// **Phase 2 – Capture**
///   Create an audio capture `Stream` with `TARGET_OBJECT` set to the serial
///   we found, negotiate F32LE format, and run the main-loop indefinitely.
///   The `process` callback computes RMS dB per buffer and, when the threshold
///   is exceeded, sends an `AudioEvent` to the fishing loop.
fn run_pipewire(
    app_name_match: &str,
    db_threshold: f32,
    cooldown: Duration,
    tx: Sender<AudioEvent>,
    ready_tx: std::sync::mpsc::SyncSender<Result<String, String>>,
) -> Result<()> {
    pw::init();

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

    // -----------------------------------------------------------------------
    // Phase 1: Find WoW's audio node via the registry.
    // -----------------------------------------------------------------------
    //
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

            println!(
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

    println!(
        "[audio] Searching for PipeWire node with application.name containing '{}'...",
        app_name_match
    );

    // Blocks until the registry callback calls `ml.quit()`.
    mainloop.run();

    // Grab the results.
    let serial = target_serial
        .borrow()
        .clone()
        .context("PipeWire main-loop exited without finding a matching node")?;
    let display = target_display
        .borrow()
        .clone()
        .unwrap_or_else(|| "unknown".into());

    // Drop the registry listener — we don't need it during phase 2 and leaving
    // it active would call `ml.quit()` again if another WoW node appears,
    // which would interrupt our capture main-loop.
    drop(_registry_listener);

    // -----------------------------------------------------------------------
    // Phase 2: Create a capture stream targeting the discovered node.
    // -----------------------------------------------------------------------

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

    let stream = pw::stream::StreamBox::new(&core, "fish-watch", props)
        .context("Failed to create PipeWire stream")?;

    // User-data that lives inside the stream and is passed to every callback.
    let stream_data = StreamData {
        format: AudioInfoRaw::new(),
        tx,
        db_threshold,
        cooldown,
        // Allow the very first detection to fire immediately.
        last_trigger: Instant::now() - cooldown,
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

            println!(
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
            // Number of individual f32 sample values in this buffer.
            let n_samples = data.chunk().size() as usize / mem::size_of::<f32>();

            if n_channels == 0 || n_samples == 0 {
                return;
            }

            let Some(bytes) = data.data() else {
                return;
            };

            // -----------------------------------------------------------
            // Compute RMS dB (mono-mixed).
            //
            // PipeWire gives us a raw byte slice (`&[u8]`).  We asked for
            // F32LE in the format enumeration, so every 4 bytes is one
            // little-endian f32 sample.  Samples are interleaved:
            //   [ch0_frame0, ch1_frame0, ..., ch0_frame1, ch1_frame1, ...]
            //
            // We average across channels to get a mono value per frame,
            // then compute RMS over all frames, and convert to dB.
            // -----------------------------------------------------------
            let n_frames = n_samples / n_channels;
            let mut sum_sq: f64 = 0.0;

            for frame_idx in 0..n_frames {
                let mut mono: f32 = 0.0;

                for ch in 0..n_channels {
                    let sample_idx = frame_idx * n_channels + ch;
                    let byte_off = sample_idx * mem::size_of::<f32>();
                    let end = byte_off + mem::size_of::<f32>();

                    // Safety: bounds are checked by `n_samples` which was
                    // derived from `chunk().size()`.
                    if end > bytes.len() {
                        break;
                    }

                    let sample = f32::from_le_bytes(
                        bytes[byte_off..end]
                            .try_into()
                            .expect("slice length mismatch"),
                    );
                    mono += sample;
                }

                mono /= n_channels as f32;
                sum_sq += (mono as f64) * (mono as f64);
            }

            let rms = (sum_sq / n_frames as f64).sqrt() as f32;
            // Convert linear RMS amplitude to decibels.
            // Silence (rms == 0) maps to -infinity, which will never exceed
            // the threshold.
            let db = if rms > 0.0 {
                20.0 * rms.log10()
            } else {
                -f32::INFINITY
            };

            // -----------------------------------------------------------
            // Threshold + cooldown check.
            //
            // Because the `process` callback gives us `&mut StreamData` we
            // can update `last_trigger` directly — no Mutex needed.
            // -----------------------------------------------------------
            if db >= user_data.db_threshold {
                let now = Instant::now();
                if now.duration_since(user_data.last_trigger) >= user_data.cooldown {
                    user_data.last_trigger = now;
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

    // Block forever (or until the process exits).  The `process` callback
    // fires on the RT thread; everything else on this thread is idle.
    mainloop.run();

    // Clean-up (only reached if something calls `mainloop.quit()`).
    unsafe {
        pw::deinit();
    }

    Ok(())
}
