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
    // Initialise PipeWire once for the lifetime of the process.
    // pw::init() / pw::deinit() maintain a global refcount in libpipewire;
    // after deinit() zeros it out, global state (thread pools, plugin
    // loaders, etc.) cannot be safely re-initialised, so we call init()
    // exactly once here rather than inside the per-session PipeWire thread.
    pw::init();

    // Set up the channel-based logger.  The sending half goes to the logger
    // (which `log::info!` etc. write into from any thread), the receiving
    // half goes to the GUI so it can display the entries.
    let (log_tx, log_rx) = bounded(2048);
    logger::init(log_tx);

    log::info!("fisherwatch starting up");

    // Configure the native window.
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default().with_inner_size([650.0, 750.0]),
        ..Default::default()
    };

    // Launch the GUI on the main thread.  This blocks until the window is
    // closed.  FisherWatchApp::drop then signals and joins the bot thread,
    // which in turn drops AudioListener and cleans up the PipeWire thread.
    eframe::run_native(
        "fisherwatch",
        options,
        Box::new(move |_cc| Ok(Box::new(gui::FisherWatchApp::new(log_rx)))),
    )
    .map_err(|e| anyhow::anyhow!("GUI error: {}", e))?;

    // SAFETY: eframe::run_native() returning means the window has closed and
    // FisherWatchApp::drop has already run.  That signals and joins the bot
    // thread, which drops AudioListener, which signals and joins the PipeWire
    // thread.  All PipeWire objects are therefore destroyed before this point,
    // satisfying deinit()'s requirement that no PipeWire threads are running
    // and no PipeWire resources remain alive.
    unsafe { pw::deinit() };

    Ok(())
}
