use std::time::{Duration, Instant};

/// A detection only consumes the cooldown when the bot is actually listening.
#[derive(Debug, Default, PartialEq)]
pub(super) enum Window {
    #[default]
    Idle,
    Listening {
        deadline: Instant,
        peak: Option<f32>,
    },
    Splash(f32),
}

pub(super) struct Detector {
    threshold: f32,
    cooldown: Duration,
    last_trigger: Option<Instant>,
    window: Window,
}

impl Detector {
    pub(super) fn new(threshold: f32, cooldown: Duration) -> Self {
        Self {
            threshold,
            cooldown,
            last_trigger: None,
            window: Window::Idle,
        }
    }

    pub(super) fn start(&mut self, deadline: Instant) {
        self.window = Window::Listening {
            deadline,
            peak: None,
        };
    }

    pub(super) fn listening(&self) -> bool {
        matches!(self.window, Window::Listening { .. })
    }

    pub(super) fn observe(&mut self, db: f32, now: Instant) {
        let Window::Listening { deadline, peak } = &mut self.window else {
            return;
        };
        if now >= *deadline {
            return;
        }
        *peak = Some(peak.map_or(db, |previous| previous.max(db)));
        if db >= self.threshold
            && self
                .last_trigger
                .is_none_or(|last| now.duration_since(last) >= self.cooldown)
        {
            self.last_trigger = Some(now);
            self.window = Window::Splash(db);
        }
    }

    pub(super) fn finish(&mut self) -> Window {
        std::mem::take(&mut self.window)
    }
}

/// RMS across complete, interleaved F32LE frames. Sum power, not channel
/// amplitudes: opposite-phase stereo channels must not cancel one another.
/// `None` means no usable frames, distinct from digital silence (-∞ dBFS).
pub(super) fn rms_db(bytes: &[u8], channels: usize) -> Option<f32> {
    let frame_bytes = channels.checked_mul(size_of::<f32>())?;
    let complete = bytes.len().checked_div(frame_bytes)? * frame_bytes;
    if complete == 0 {
        return None;
    }
    let samples = bytes[..complete].chunks_exact(size_of::<f32>());
    let count = samples.len();
    let mut sum = 0.0;
    for sample in samples {
        let value = f64::from(f32::from_le_bytes(sample.try_into().ok()?));
        sum += value * value;
    }
    if !sum.is_finite() {
        return None;
    }
    Some((10.0 * (sum / count as f64).log10()) as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn level(samples: &[f32], channels: usize) -> Option<f32> {
        let bytes: Vec<_> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
        rms_db(&bytes, channels)
    }

    #[test]
    fn stereo_measures_power_without_phase_cancellation() {
        for (samples, channels, expected) in [
            (&[0.5, 0.5][..], 1, -6.0206),
            (&[0.5, -0.5][..], 2, -6.0206),
            (&[1.0, 0.0][..], 2, -3.0103),
            (&[0.5, 0.5, 1.0][..], 2, -6.0206),
        ] {
            assert!((level(samples, channels).unwrap() - expected).abs() < 0.001);
        }
    }

    #[test]
    fn silence_is_not_a_missing_or_corrupted_frame() {
        assert_eq!(level(&[0.0, 0.0], 2), Some(f32::NEG_INFINITY));
        assert_eq!(level(&[0.5], 2), None);
        assert_eq!(level(&[0.5], 0), None);
        assert_eq!(level(&[f32::INFINITY], 1), None);
        assert_eq!(level(&[f32::NAN], 1), None);
    }

    #[test]
    fn cast_noise_does_not_mask_the_first_splash_and_cooldown_expires_at_the_boundary() {
        let now = Instant::now();
        let cooldown = Duration::from_millis(500);
        let mut detector = Detector::new(-24.0, cooldown);
        detector.observe(0.0, now);
        detector.start(now + Duration::from_secs(1));
        detector.observe(-24.0, now);
        detector.observe(-10.0, now);
        assert_eq!(detector.finish(), Window::Splash(-24.0));

        detector.start(now + Duration::from_secs(1));
        detector.observe(-8.0, now + cooldown - Duration::from_nanos(1));
        assert!(detector.listening());
        detector.observe(-23.0, now + cooldown);
        assert_eq!(detector.finish(), Window::Splash(-23.0));
    }

    #[test]
    fn late_buffers_cannot_change_the_peak_or_mask_the_next_splash() {
        let deadline = Instant::now() + Duration::from_secs(1);
        let mut detector = Detector::new(-24.0, Duration::from_secs(1));
        detector.start(deadline);
        detector.observe(-30.0, deadline - Duration::from_nanos(1));
        detector.observe(-5.0, deadline);
        detector.observe(-1.0, deadline + Duration::from_millis(1));
        assert_eq!(
            detector.finish(),
            Window::Listening {
                deadline,
                peak: Some(-30.0)
            }
        );
        detector.start(deadline + Duration::from_secs(1));
        detector.observe(-20.0, deadline + Duration::from_millis(2));
        assert_eq!(detector.finish(), Window::Splash(-20.0));
    }

    #[test]
    fn quiet_windows_report_their_own_peak_not_the_previous_cast() {
        let mut detector = Detector::new(-24.0, Duration::ZERO);
        let now = Instant::now();
        detector.start(now + Duration::from_secs(1));
        for amplitude in [0.01, 0.05, 0.02] {
            detector.observe(level(&[amplitude], 1).unwrap(), now);
        }
        let Window::Listening {
            peak: Some(peak), ..
        } = detector.finish()
        else {
            panic!("quiet samples must not trigger");
        };
        assert!((peak + 26.0206).abs() < 0.001);
        detector.start(now + Duration::from_secs(1));
        detector.observe(level(&[0.1], 1).unwrap(), now);
        assert_eq!(detector.finish(), Window::Splash(-20.0));
    }
}
