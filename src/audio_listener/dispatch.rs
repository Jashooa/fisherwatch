use std::io;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};
use pipewire::loop_::LoopRc;

use super::Events;

const STOP_INTERVAL: Duration = Duration::from_millis(100);

#[derive(PartialEq)]
pub(super) enum Wake {
    Ready,
    Timeout,
    Stopped,
}

/// Keep the loop on this thread even between polls. On older PipeWire versions
/// an unowned loop can execute non-RT callbacks on the invoking data thread.
pub(super) struct Dispatch<'a> {
    event_loop: LoopRc,
    pub(super) events: Rc<Events>,
    stop: &'a AtomicBool,
}

impl<'a> Dispatch<'a> {
    pub(super) fn new(event_loop: LoopRc, events: Rc<Events>, stop: &'a AtomicBool) -> Self {
        // SAFETY: The !Send guard pairs this call with leave in Drop. All
        // dispatches use iterate_unguarded, including during discovery.
        unsafe { event_loop.enter() };
        Self {
            event_loop,
            events,
            stop,
        }
    }

    pub(super) fn active(&self) -> Result<bool> {
        self.poll(Duration::ZERO)?;
        Ok(!self.stop.load(Ordering::Relaxed))
    }

    pub(super) fn wait_until(
        &self,
        deadline: Option<Instant>,
        ready: impl Fn() -> bool,
    ) -> Result<Wake> {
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
                // PipeWire rounds down to whole milliseconds.
                interval = remaining.clamp(Duration::from_millis(1), STOP_INTERVAL);
            }
            self.poll(interval)?;
        }
    }

    fn poll(&self, interval: Duration) -> Result<()> {
        // SAFETY: Dispatch owns the entered loop, on this thread, for its lifetime.
        let status = unsafe { self.event_loop.iterate_unguarded(interval) };
        if let Some(error) = self.events.failure.take() {
            return Err(error);
        }
        ensure!(
            !super::stalled(self.events.last_frame.get(), Instant::now()),
            "Audio capture stalled; check the game's playback stream"
        );
        if status < 0 {
            let error = io::Error::from_raw_os_error(-status);
            if error.kind() != io::ErrorKind::Interrupted {
                return Err(error).context("PipeWire event loop failed");
            }
        }
        Ok(())
    }
}

impl Drop for Dispatch<'_> {
    fn drop(&mut self) {
        // SAFETY: Pairs with new. The stream disconnects before this guard
        // drops, while callbacks are still registered for any queued events.
        unsafe { self.event_loop.leave() };
    }
}
