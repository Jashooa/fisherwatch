use std::io::{self, Write};

use chrono::Local;
use crossbeam_channel::Sender;

#[derive(Clone, Copy)]
pub(crate) enum Kind {
    Info,
    Phase,
    Splash,
    Warning,
    Error,
}

pub(crate) struct Entry {
    pub(crate) time: String,
    pub(crate) kind: Kind,
    pub(crate) message: String,
}

struct ChannelLogger {
    tx: Sender<Entry>,
}

impl log::Log for ChannelLogger {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        metadata.level() <= log::Level::Info && metadata.target().starts_with("fisherwatch")
    }

    fn log(&self, record: &log::Record) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let kind = match (record.level(), record.target()) {
            (log::Level::Error, _) => Kind::Error,
            (log::Level::Warn, _) => Kind::Warning,
            (_, "fisherwatch::phase") => Kind::Phase,
            (_, "fisherwatch::splash") => Kind::Splash,
            _ => Kind::Info,
        };
        let time = Local::now().format("%H:%M:%S").to_string();
        let mut message = record.args().to_string();
        if message.contains(['\r', '\n']) {
            message = message.replace(['\r', '\n'], " ");
        }
        // Neither terminal failure nor a full GUI queue should halt fishing.
        let _ = writeln!(io::stderr().lock(), "[{time}] {message}");
        let _ = self.tx.try_send(Entry {
            time,
            kind,
            message,
        });
    }

    fn flush(&self) {}
}

pub(crate) fn init(tx: Sender<Entry>) {
    log::set_boxed_logger(Box::new(ChannelLogger { tx })).expect("logger already initialised");
    log::set_max_level(log::LevelFilter::Info);
}
