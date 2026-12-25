use std::io::{self, Write};

use chrono::Local;
use crossbeam_channel::Sender;

/// A [`log::Log`] implementation that formats each record with an `[HH:MM:SS]`
/// timestamp and sends the resulting string over a crossbeam channel.
///
/// The GUI drains the receiving end every frame to populate the log viewer.
/// Messages are also echoed to stderr so they're visible if the GUI isn't up yet
/// (e.g. during early init) or when running under a terminal for debugging.
struct ChannelLogger {
    tx: Sender<String>,
}

impl log::Log for ChannelLogger {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        metadata.level() <= log::Level::Info && metadata.target().starts_with("fisherwatch")
    }

    fn log(&self, record: &log::Record) {
        if !self.enabled(record.metadata()) {
            return;
        }

        let timestamp = Local::now().format("%H:%M:%S");
        let line = format!("[{}] {}", timestamp, record.args());

        // A closed terminal pipe must not take down the worker or its GUI.
        let _ = writeln!(io::stderr().lock(), "{line}");

        // Best-effort send — if the channel is full or disconnected we just
        // drop the message rather than blocking or panicking.
        let _ = self.tx.try_send(line);
    }

    fn flush(&self) {}
}

/// Install the channel logger as the global `log` backend.
///
/// Must be called **once**, before any `log::info!` / `log::warn!` / etc.
/// calls.  `tx` is the sending half of a bounded crossbeam channel whose
/// receiving end is owned by the GUI.
pub(crate) fn init(tx: Sender<String>) {
    log::set_boxed_logger(Box::new(ChannelLogger { tx }))
        .expect("logger already initialised — init() must only be called once");
    log::set_max_level(log::LevelFilter::Info);
}
