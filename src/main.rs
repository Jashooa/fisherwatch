mod audio_listener;
mod bot;
mod config;
mod gui;
mod keys;
mod logger;
mod settings;
mod virtual_keyboard;

use anyhow::Result;
use crossbeam_channel::bounded;
use pipewire as pw;

fn main() -> Result<()> {
    const LOG_CAPACITY: usize = 2048;
    let (log_tx, log_rx) = bounded(LOG_CAPACITY);
    logger::init(log_tx);
    log::info!("fisherwatch starting up");

    let (store, settings) = settings::SettingsStore::open()?;
    let options = eframe::NativeOptions {
        viewport: gui::viewport(&settings),
        ..Default::default()
    };

    pw::init();
    let result = eframe::run_native(
        "fisherwatch",
        options,
        Box::new(move |cc| {
            Ok(Box::new(gui::FisherWatchApp::new(
                &cc.egui_ctx,
                log_rx,
                store,
                settings,
            )))
        }),
    );

    // SAFETY: The app owns the bot. Its Drop joins the only worker, which
    // releases all PipeWire objects before returning, including on errors.
    unsafe { pw::deinit() };
    result.map_err(|error| anyhow::anyhow!("GUI error: {error}"))
}
