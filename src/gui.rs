use crate::bot::{BotHandle, LureSchedule};
use crate::config::Config;
use crate::config_editor::ConfigEditor;
use crate::keys::{SELECTABLE_KEYS, key_label};
use crossbeam_channel::Receiver;
use eframe::egui;
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

/// Maximum number of log lines kept in the scrollback buffer.
const MAX_LOG_ENTRIES: usize = 1000;

// ---------------------------------------------------------------------------
// The top-level egui application
// ---------------------------------------------------------------------------

/// The egui application shown by `eframe::run_native`.
///
/// Layout (top → bottom):
///
/// ```text
/// ┌──────────────────────────────────────────┐
/// │  🐟 fisherwatch            ● status  [▶] │  ← header
/// ├──────────────────────────────────────────┤
/// │  ▸ Settings (collapsible)                │  ← config editor
/// ├──────────────────────────────────────────┤
/// │  📋 Log                          [Clear] │  ← log viewer
/// │  ┌──────────────────────────────────────┐│
/// │  │ [12:34:56] Casting...                ││
/// │  │ [12:34:58] Listening for splash...   ││
/// │  │ ...                                  ││
/// │  └──────────────────────────────────────┘│
/// └──────────────────────────────────────────┘
/// ```
pub(crate) struct FisherWatchApp {
    /// Receiving end of the channel-logger.  Every `log::info!` / `log::warn!`
    /// etc. from any thread ends up here as a pre-formatted string.
    log_rx: Receiver<String>,

    /// Ring-buffer of the last [`MAX_LOG_ENTRIES`] log lines.
    logs: VecDeque<String>,

    /// Editable config values shown in the Settings section.
    editor: ConfigEditor,
    /// Lure application time shared across bot stop/start cycles.
    lure_schedule: Arc<LureSchedule>,

    /// Handle to the bot thread, if it is currently running.
    bot_handle: Option<BotHandle>,

    /// When `true` the log scroll-area sticks to the bottom so new entries
    /// are always visible.
    auto_scroll: bool,
}

impl FisherWatchApp {
    /// Create the app with the default config and the log-channel receiver.
    pub(crate) fn new(log_rx: Receiver<String>) -> Self {
        Self {
            log_rx,
            logs: VecDeque::with_capacity(MAX_LOG_ENTRIES),
            editor: ConfigEditor::from_config(&Config::default()),
            lure_schedule: Arc::new(LureSchedule::default()),
            bot_handle: None,
            auto_scroll: true,
        }
    }

    // -- helpers ------------------------------------------------------------

    /// Pull any queued log lines into the in-memory ring-buffer, evicting the
    /// oldest entries when we exceed [`MAX_LOG_ENTRIES`].
    fn drain_logs(&mut self) {
        while let Ok(line) = self.log_rx.try_recv() {
            self.logs.push_back(line);
            if self.logs.len() > MAX_LOG_ENTRIES {
                self.logs.pop_front();
            }
        }
    }

    /// `true` while the bot thread is alive.
    fn is_running(&self) -> bool {
        self.bot_handle.is_some()
    }

    /// If the bot thread exited on its own (e.g. error), transition back to
    /// idle so the UI re-enables the Start button and settings.
    fn check_bot_finished(&mut self) {
        let finished = self.bot_handle.as_ref().map_or(false, |h| h.is_finished());

        if finished {
            if let Some(handle) = self.bot_handle.take() {
                // Join to collect any panics (logged to stderr).
                handle.join();
            }
        }
    }

    /// Spawn the bot thread with the current editor config.
    fn start_bot(&mut self) {
        log::info!("Starting bot...");
        let config = self.editor.to_config();
        self.bot_handle = Some(BotHandle::spawn(config, Arc::clone(&self.lure_schedule)));
    }

    /// Signal the bot thread to stop.  The actual join happens in
    /// [`check_bot_finished`] on the next frame.
    fn stop_bot(&mut self) {
        if let Some(ref handle) = self.bot_handle {
            log::info!("Stopping bot...");
            handle.stop();
        }
    }

    // -- drawing ------------------------------------------------------------

    /// Render the collapsible config editor inside a grid.
    fn draw_settings(&mut self, ui: &mut egui::Ui) {
        egui::Grid::new("settings_grid")
            .num_columns(2)
            .spacing([12.0, 6.0])
            .show(ui, |ui| {
                // -- Cast key ------------------------------------------------
                ui.label("Cast key:");
                egui::ComboBox::from_id_salt("cast_key")
                    .selected_text(key_label(SELECTABLE_KEYS[self.editor.cast_key_idx]))
                    .show_ui(ui, |ui| {
                        for (i, &key) in SELECTABLE_KEYS.iter().enumerate() {
                            ui.selectable_value(&mut self.editor.cast_key_idx, i, key_label(key));
                        }
                    });
                ui.end_row();

                // -- Interact key --------------------------------------------
                ui.label("Interact key:");
                egui::ComboBox::from_id_salt("interact_key")
                    .selected_text(key_label(SELECTABLE_KEYS[self.editor.interact_key_idx]))
                    .show_ui(ui, |ui| {
                        for (i, &key) in SELECTABLE_KEYS.iter().enumerate() {
                            ui.selectable_value(
                                &mut self.editor.interact_key_idx,
                                i,
                                key_label(key),
                            );
                        }
                    });
                ui.end_row();
                // -- Lure refresh -------------------------------------------
                ui.label("Lure refresh:");
                ui.checkbox(&mut self.editor.lure_enabled, "Enabled");
                ui.end_row();


                // -- Lure key ------------------------------------------------
                ui.label("Lure key:");
                egui::ComboBox::from_id_salt("lure_key")
                    .selected_text(key_label(SELECTABLE_KEYS[self.editor.lure_key_idx]))
                    .show_ui(ui, |ui| {
                        for (i, &key) in SELECTABLE_KEYS.iter().enumerate() {
                            ui.selectable_value(&mut self.editor.lure_key_idx, i, key_label(key));
                        }
                    });
                ui.end_row();

                // -- Fishing rod key -----------------------------------------
                ui.label("Fishing rod key:");
                egui::ComboBox::from_id_salt("fishing_rod_key")
                    .selected_text(key_label(SELECTABLE_KEYS[self.editor.fishing_rod_key_idx]))
                    .show_ui(ui, |ui| {
                        for (i, &key) in SELECTABLE_KEYS.iter().enumerate() {
                            ui.selectable_value(
                                &mut self.editor.fishing_rod_key_idx,
                                i,
                                key_label(key),
                            );
                        }
                    });
                ui.end_row();

                // -- Lure duration -------------------------------------------
                ui.label("Lure duration:");
                ui.add(
                    egui::DragValue::new(&mut self.editor.lure_duration_seconds)
                        .speed(10)
                        .range(1..=86_400)
                        .suffix(" s"),
                );
                ui.end_row();

                // -- Delay after lure cast ----------------------------------
                ui.label("Post-lure delay:");
                ui.add(
                    egui::DragValue::new(&mut self.editor.post_lure_delay_seconds)
                        .speed(1)
                        .range(0..=60)
                        .suffix(" s"),
                );
                ui.end_row();

                // -- dB threshold --------------------------------------------
                ui.label("dB threshold:");
                ui.add(
                    egui::DragValue::new(&mut self.editor.db_threshold)
                        .speed(0.5)
                        .range(-60.0..=0.0)
                        .suffix(" dB"),
                );
                ui.end_row();

                // -- Cast delay ----------------------------------------------
                ui.label("Cast delay:");
                ui.add(
                    egui::DragValue::new(&mut self.editor.cast_delay_ms)
                        .speed(50)
                        .range(0..=10_000)
                        .suffix(" ms"),
                );
                ui.end_row();

                // -- Listen timeout ------------------------------------------
                ui.label("Listen timeout:");
                ui.add(
                    egui::DragValue::new(&mut self.editor.listen_timeout_ms)
                        .speed(500)
                        .range(1_000..=120_000)
                        .suffix(" ms"),
                );
                ui.end_row();

                // -- React delay (min – max) ---------------------------------
                ui.label("React delay:");
                ui.horizontal(|ui| {
                    ui.add(
                        egui::DragValue::new(&mut self.editor.react_delay_min_ms)
                            .speed(10)
                            .range(0..=5_000)
                            .suffix(" ms"),
                    );
                    ui.label("–");
                    ui.add(
                        egui::DragValue::new(&mut self.editor.react_delay_max_ms)
                            .speed(10)
                            .range(0..=5_000)
                            .suffix(" ms"),
                    );
                });
                ui.end_row();

                // -- Recast delay (min – max) --------------------------------
                ui.label("Recast delay:");
                ui.horizontal(|ui| {
                    ui.add(
                        egui::DragValue::new(&mut self.editor.recast_delay_min_ms)
                            .speed(50)
                            .range(0..=10_000)
                            .suffix(" ms"),
                    );
                    ui.label("–");
                    ui.add(
                        egui::DragValue::new(&mut self.editor.recast_delay_max_ms)
                            .speed(50)
                            .range(0..=10_000)
                            .suffix(" ms"),
                    );
                });
                ui.end_row();

                // -- Detection cooldown --------------------------------------
                ui.label("Detection cooldown:");
                ui.add(
                    egui::DragValue::new(&mut self.editor.detection_cooldown_ms)
                        .speed(50)
                        .range(0..=5_000)
                        .suffix(" ms"),
                );
                ui.end_row();

                // -- Application name match ----------------------------------
                ui.label("App name match:");
                ui.text_edit_singleline(&mut self.editor.app_name_match);
                ui.end_row();
            });
    }
}

// ---------------------------------------------------------------------------
// Graceful shutdown
// ---------------------------------------------------------------------------

impl Drop for FisherWatchApp {
    fn drop(&mut self) {
        // When the window closes, eframe drops FisherWatchApp.  At that point
        // the event loop is already gone, so blocking briefly here is fine.
        // We signal the bot to stop and join its thread so that:
        //   - the bot thread exits cleanly rather than being killed mid-cast
        //   - the AudioListener is dropped, which in turn signals the PipeWire
        //     thread to quit via its own Drop impl
        //   - any panic in the bot thread is surfaced to stderr
        if let Some(handle) = self.bot_handle.take() {
            handle.stop();
            handle.join();
        }
    }
}

// ---------------------------------------------------------------------------
// eframe::App — called every frame by the egui event loop
// ---------------------------------------------------------------------------

impl eframe::App for FisherWatchApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Ingest new log lines and check if the bot thread has exited.
        self.drain_logs();
        self.check_bot_finished();

        let running = self.is_running();

        // ===================================================================
        // Header bar: title + status indicator + start / stop button
        // ===================================================================
        egui::TopBottomPanel::top("header").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.heading("\u{1F41F} fisherwatch"); // 🐟

                // Right-aligned status + button.
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if running {
                        if ui.button("\u{23F9} Stop").clicked() {
                            self.stop_bot();
                        }
                        ui.colored_label(egui::Color32::from_rgb(80, 200, 80), "\u{25CF} Running");
                    } else {
                        if ui.button("\u{25B6} Start").clicked() {
                            self.start_bot();
                        }
                        ui.colored_label(egui::Color32::GRAY, "\u{25CF} Stopped");
                    }
                });
            });
        });

        // ===================================================================
        // Central panel: collapsible settings + log viewer
        // ===================================================================
        egui::CentralPanel::default().show(ctx, |ui| {
            // -- Settings (collapsible) -------------------------------------
            egui::CollapsingHeader::new("\u{2699} Settings").show(ui, |ui| {
                // Disable editing while the bot is running so the user
                // can't change values out from under the active loop.
                ui.add_enabled_ui(!running, |ui| {
                    self.draw_settings(ui);
                });
            });

            ui.separator();

            // -- Log header -------------------------------------------------
            ui.horizontal(|ui| {
                ui.heading("\u{1F4CB} Log"); // 📋

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.checkbox(&mut self.auto_scroll, "Auto-scroll");
                    if ui.button("Clear").clicked() {
                        self.logs.clear();
                    }
                });
            });

            // -- Log scroll area --------------------------------------------
            //
            // `show_rows` virtualises the list so only visible rows are
            // actually laid out — keeps the UI fast even at 1 000 entries.
            // `stick_to_bottom` keeps the view pinned to the newest entry
            // when auto-scroll is enabled.
            let row_height = ui.text_style_height(&egui::TextStyle::Monospace);

            egui::ScrollArea::vertical()
                .auto_shrink(false)
                .stick_to_bottom(self.auto_scroll)
                .show_rows(ui, row_height, self.logs.len(), |ui, row_range| {
                    for i in row_range {
                        if let Some(line) = self.logs.get(i) {
                            ui.label(egui::RichText::new(line).monospace().size(12.0));
                        }
                    }
                });
        });

        // Ask egui to repaint every 100 ms so fresh log entries appear
        // promptly even when the user isn't interacting with the window.
        ctx.request_repaint_after(Duration::from_millis(100));
    }
}
#[cfg(test)]
mod tests {
    use super::FisherWatchApp;

    #[test]
    fn headless_settings_draw_shows_lure_controls() {
        let (_, log_rx) = crossbeam_channel::unbounded();
        let mut app = FisherWatchApp::new(log_rx);
        let output = egui::Context::default().run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| app.draw_settings(ui));
        });

        let text = output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::epaint::Shape::Text(shape) => Some(shape.galley.job.text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("");

        assert!(text.contains("Lure refresh:"));
        assert!(text.contains("Enabled"));
        assert!(text.contains("Post-lure delay:"));
    }
}
