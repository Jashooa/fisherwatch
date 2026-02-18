use anyhow::{Context, Result, bail};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use crossbeam_channel::{Receiver, Sender, bounded};
use std::time::Instant;

use crate::config::Config;

/// A message sent from the audio callback to the main thread.
pub enum AudioEvent {
    /// A volume spike was detected; carries the measured dB value.
    SplashDetected(f32),
}

/// Listens to an audio input device (PipeWire node via cpal) and detects
/// volume spikes above a configured dB threshold.
pub struct AudioListener {
    /// Receiving end — the main loop calls `wait_for_splash()` which reads from here.
    rx: Receiver<AudioEvent>,
    /// The cpal stream must be kept alive for the duration of listening.
    /// Dropping it stops audio capture.
    _stream: cpal::Stream,
}

impl AudioListener {
    /// Build a new `AudioListener`.
    ///
    /// * Picks an input device matching `config.audio_device_hint` (or the default).
    /// * Spawns a cpal input stream that continuously computes RMS dB per chunk
    ///   and sends an `AudioEvent::SplashDetected` when the threshold is exceeded,
    ///   respecting the detection cooldown.
    pub fn new(config: &Config) -> Result<Self> {
        let host = cpal::default_host();

        let device = match &config.audio_device_hint {
            Some(hint) => {
                let hint_lower = hint.to_lowercase();
                host.input_devices()
                    .context("Failed to enumerate input devices")?
                    .find(|d| {
                        d.description()
                            .map(|desc| desc.name().to_lowercase().contains(&hint_lower))
                            .unwrap_or(false)
                    })
                    .with_context(|| format!("No input device matching '{}'", hint))?
            }
            None => host
                .default_input_device()
                .context("No default input device found")?,
        };

        let device_name = device
            .description()
            .map(|desc| desc.name().to_string())
            .unwrap_or_else(|_| "unknown".into());
        println!("[audio] Using input device: {}", device_name);

        let supported_config = device
            .default_input_config()
            .context("Failed to get default input config")?;

        println!(
            "[audio] Format: {:?}, channels: {}, sample rate: {}",
            supported_config.sample_format(),
            supported_config.channels(),
            supported_config.sample_rate(),
        );

        let stream_config: cpal::StreamConfig = supported_config.clone().into();
        let sample_format = supported_config.sample_format();
        let channels = stream_config.channels as usize;

        let db_threshold = config.db_threshold;
        let cooldown = config.detection_cooldown;

        let (tx, rx): (Sender<AudioEvent>, Receiver<AudioEvent>) = bounded(16);

        // Shared state for the audio callback — kept small so it's Send-friendly.
        let last_trigger = std::sync::Arc::new(std::sync::Mutex::new(
            Instant::now() - cooldown, // allow immediate first trigger
        ));

        let err_callback = |err| {
            eprintln!("[audio] Stream error: {}", err);
        };

        let stream = match sample_format {
            cpal::SampleFormat::F32 => {
                let lt = last_trigger.clone();
                let tx = tx.clone();
                device.build_input_stream(
                    &stream_config,
                    move |data: &[f32], _: &cpal::InputCallbackInfo| {
                        process_samples(data, channels, db_threshold, &cooldown, &lt, &tx);
                    },
                    err_callback,
                    None,
                )?
            }
            cpal::SampleFormat::I16 => {
                let lt = last_trigger.clone();
                let tx = tx.clone();
                device.build_input_stream(
                    &stream_config,
                    move |data: &[i16], _: &cpal::InputCallbackInfo| {
                        // Convert i16 → f32 normalised to [-1.0, 1.0]
                        let float_data: Vec<f32> =
                            data.iter().map(|&s| s as f32 / i16::MAX as f32).collect();
                        process_samples(&float_data, channels, db_threshold, &cooldown, &lt, &tx);
                    },
                    err_callback,
                    None,
                )?
            }
            cpal::SampleFormat::U16 => {
                let lt = last_trigger.clone();
                let tx = tx.clone();
                device.build_input_stream(
                    &stream_config,
                    move |data: &[u16], _: &cpal::InputCallbackInfo| {
                        let float_data: Vec<f32> = data
                            .iter()
                            .map(|&s| (s as f32 / u16::MAX as f32) * 2.0 - 1.0)
                            .collect();
                        process_samples(&float_data, channels, db_threshold, &cooldown, &lt, &tx);
                    },
                    err_callback,
                    None,
                )?
            }
            fmt => bail!("Unsupported sample format: {:?}", fmt),
        };

        stream.play().context("Failed to start audio stream")?;
        println!("[audio] Stream started, listening...");

        Ok(Self {
            rx,
            _stream: stream,
        })
    }

    /// Block until a splash is detected **or** the given timeout elapses.
    ///
    /// Returns the detected dB value on success, or an error on timeout.
    pub fn wait_for_splash(&self, timeout: std::time::Duration) -> Result<f32> {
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

    /// Drain any pending splash events (useful between cast cycles to avoid
    /// acting on stale detections).
    pub fn drain(&self) {
        while self.rx.try_recv().is_ok() {}
    }
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// Compute RMS dB from a buffer of f32 samples (mono-mixed), and send an
/// event if the threshold is exceeded and the cooldown has elapsed.
fn process_samples(
    data: &[f32],
    channels: usize,
    db_threshold: f32,
    cooldown: &std::time::Duration,
    last_trigger: &std::sync::Arc<std::sync::Mutex<Instant>>,
    tx: &Sender<AudioEvent>,
) {
    if data.is_empty() {
        return;
    }

    // Mono-mix by averaging across channels, then compute RMS.
    let frame_count = data.len() / channels.max(1);
    if frame_count == 0 {
        return;
    }

    let mut sum_sq: f64 = 0.0;
    for frame in data.chunks(channels) {
        let mono: f32 = frame.iter().sum::<f32>() / channels as f32;
        sum_sq += (mono as f64) * (mono as f64);
    }

    let rms = (sum_sq / frame_count as f64).sqrt() as f32;
    let db = if rms > 0.0 {
        20.0 * rms.log10()
    } else {
        -f32::INFINITY
    };

    if db >= db_threshold {
        let mut last = last_trigger.lock().unwrap();
        if last.elapsed() >= *cooldown {
            *last = Instant::now();
            // Non-blocking send — if the channel is full we silently drop;
            // the main loop will catch the next one.
            let _ = tx.try_send(AudioEvent::SplashDetected(db));
        }
    }
}
