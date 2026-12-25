mod audio_listener;
mod bot;
mod config;
mod config_editor;
mod gui;
mod keys;
mod logger;
mod virtual_keyboard;

use anyhow::Result;
use crossbeam_channel::bounded;
use pipewire as pw;

fn main() -> Result<()> {
    const LOG_CAPACITY: usize = 2048;
    let (log_tx, log_rx) = bounded(LOG_CAPACITY);
    logger::init(log_tx);
    log::info!("fisherwatch starting up");

    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([650.0, 750.0])
            .with_min_inner_size([400.0, 280.0]),
        ..Default::default()
    };

    pw::init();
    let result = eframe::run_native(
        "fisherwatch",
        options,
        Box::new(move |_cc| Ok(Box::new(gui::FisherWatchApp::new(log_rx)))),
    );

    // SAFETY: The app owns the bot. Its Drop joins the only worker, which
    // releases all PipeWire objects before returning, including on errors.
    unsafe { pw::deinit() };
    result.map_err(|error| anyhow::anyhow!("GUI error: {error}"))
}
