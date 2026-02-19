use crate::bot;
use crate::config::Config;
use crossbeam_channel::Receiver;
use eframe::egui;
use evdev::KeyCode;
use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// Maximum number of log lines kept in the scrollback buffer.
const MAX_LOG_ENTRIES: usize = 1000;

// ---------------------------------------------------------------------------
// Key-code helpers
// ---------------------------------------------------------------------------

/// Keys the user can pick from in the config editor combo-boxes.
/// Covers digits, letters, F-keys, and common punctuation — enough for any
/// WoW key-bind.
const SELECTABLE_KEYS: &[KeyCode] = &[
    KeyCode::KEY_0,
    KeyCode::KEY_1,
    KeyCode::KEY_2,
    KeyCode::KEY_3,
    KeyCode::KEY_4,
    KeyCode::KEY_5,
    KeyCode::KEY_6,
    KeyCode::KEY_7,
    KeyCode::KEY_8,
    KeyCode::KEY_9,
    KeyCode::KEY_A,
    KeyCode::KEY_B,
    KeyCode::KEY_C,
    KeyCode::KEY_D,
    KeyCode::KEY_E,
    KeyCode::KEY_F,
    KeyCode::KEY_G,
    KeyCode::KEY_H,
    KeyCode::KEY_I,
    KeyCode::KEY_J,
    KeyCode::KEY_K,
    KeyCode::KEY_L,
    KeyCode::KEY_M,
    KeyCode::KEY_N,
    KeyCode::KEY_O,
    KeyCode::KEY_P,
    KeyCode::KEY_Q,
    KeyCode::KEY_R,
    KeyCode::KEY_S,
    KeyCode::KEY_T,
    KeyCode::KEY_U,
    KeyCode::KEY_V,
    KeyCode::KEY_W,
    KeyCode::KEY_X,
    KeyCode::KEY_Y,
    KeyCode::KEY_Z,
    KeyCode::KEY_F1,
    KeyCode::KEY_F2,
    KeyCode::KEY_F3,
    KeyCode::KEY_F4,
    KeyCode::KEY_F5,
    KeyCode::KEY_F6,
    KeyCode::KEY_F7,
    KeyCode::KEY_F8,
    KeyCode::KEY_F9,
    KeyCode::KEY_F10,
    KeyCode::KEY_F11,
    KeyCode::KEY_F12,
    KeyCode::KEY_MINUS,
    KeyCode::KEY_EQUAL,
    KeyCode::KEY_LEFTBRACE,
    KeyCode::KEY_RIGHTBRACE,
    KeyCode::KEY_SEMICOLON,
    KeyCode::KEY_APOSTROPHE,
    KeyCode::KEY_GRAVE,
    KeyCode::KEY_BACKSLASH,
    KeyCode::KEY_COMMA,
    KeyCode::KEY_DOT,
    KeyCode::KEY_SLASH,
];

/// Pretty-print a [`KeyCode`] for the UI — strips the `KEY_` prefix so
/// `KEY_F1` becomes `"F1"`, `KEY_0` becomes `"0"`, etc.
fn key_label(key: KeyCode) -> String {
    let raw = format!("{:?}", key);
    raw.strip_prefix("KEY_").unwrap_or(&raw).to_string()
}

/// Find the index of `key` inside [`SELECTABLE_KEYS`], falling back to `0`
/// if the key isn't in the list.
fn key_index(key: KeyCode) -> usize {
    SELECTABLE_KEYS.iter().position(|&k| k == key).unwrap_or(0)
}

// ---------------------------------------------------------------------------
// Config editor — holds the raw primitive values the egui widgets bind to.
// ---------------------------------------------------------------------------

/// Mirror of [`Config`] using primitive types that are convenient for egui's
/// `DragValue` and `ComboBox` widgets.  Converted to / from a real `Config`
/// when the bot is started.
struct ConfigEditor {
    cast_key_idx: usize,
    interact_key_idx: usize,
    db_threshold: f32,
    cast_delay_ms: u32,
    listen_timeout_ms: u32,
    react_delay_min_ms: u32,
    react_delay_max_ms: u32,
    recast_delay_min_ms: u32,
    recast_delay_max_ms: u32,
    detection_cooldown_ms: u32,
    app_name_match: String,
}

impl ConfigEditor {
    /// Populate the editor from an existing [`Config`].
    fn from_config(config: &Config) -> Self {
        Self {
            cast_key_idx: key_index(config.cast_key),
            interact_key_idx: key_index(config.interact_key),
            db_threshold: config.db_threshold,
            cast_delay_ms: config.cast_delay.as_millis() as u32,
            listen_timeout_ms: config.listen_timeout.as_millis() as u32,
            react_delay_min_ms: config.react_delay_min.as_millis() as u32,
            react_delay_max_ms: config.react_delay_max.as_millis() as u32,
            recast_delay_min_ms: config.recast_delay_min.as_millis() as u32,
            recast_delay_max_ms: config.recast_delay_max.as_millis() as u32,
            detection_cooldown_ms: config.detection_cooldown.as_millis() as u32,
            app_name_match: config.app_name_match.clone(),
        }
    }

    /// Build a [`Config`] from the current editor values.
    fn to_config(&self) -> Config {
        Config {
            cast_key: SELECTABLE_KEYS[self.cast_key_idx],
            interact_key: SELECTABLE_KEYS[self.interact_key_idx],
            db_threshold: self.db_threshold,
            cast_delay: Duration::from_millis(self.cast_delay_ms as u64),
            listen_timeout: Duration::from_millis(self.listen_timeout_ms as u64),
            react_delay_min: Duration::from_millis(self.react_delay_min_ms as u64),
            react_delay_max: Duration::from_millis(self.react_delay_max_ms as u64),
            recast_delay_min: Duration::from_millis(self.recast_delay_min_ms as u64),
            recast_delay_max: Duration::from_millis(self.recast_delay_max_ms as u64),
            detection_cooldown: Duration::from_millis(self.detection_cooldown_ms as u64),
            app_name_match: self.app_name_match.clone(),
        }
    }
}

// ---------------------------------------------------------------------------
// Bot thread state
// ---------------------------------------------------------------------------

/// Tracks whether the bot thread is running and holds the handle + stop flag.
enum BotState {
    Idle,
    Running {
        handle: std::thread::JoinHandle<()>,
        stop_flag: Arc<AtomicBool>,
    },
}

// ---------------------------------------------------------------------------
// The top-level egui application
// ---------------------------------------------------------------------------

/// The egui application shown by `eframe::run_native`.
///
/// Layout (top → bottom):
///
/// ```text
/// ┌──────────────────────────────────────────┐
/// │  🐟 fisherwatch            ● status  [▶]  │  ← header
/// ├──────────────────────────────────────────┤
/// │  ▸ Settings (collapsible)                │  ← config editor
/// ├──────────────────────────────────────────┤
/// │  📋 Log              N entries   [Clear] │  ← log viewer
/// │  ┌──────────────────────────────────────┐│
/// │  │ [12:34:56] Casting...                ││
/// │  │ [12:34:58] Listening for splash...   ││
/// │  │ ...                                  ││
/// │  └──────────────────────────────────────┘│
/// └──────────────────────────────────────────┘
/// ```
pub struct FisherWatchApp {
    /// Receiving end of the channel-logger.  Every `log::info!` / `log::warn!`
    /// etc. from any thread ends up here as a pre-formatted string.
    log_rx: Receiver<String>,

    /// Ring-buffer of the last [`MAX_LOG_ENTRIES`] log lines.
    logs: VecDeque<String>,

    /// Editable config values shown in the Settings section.
    editor: ConfigEditor,

    /// Current state of the bot thread.
    bot_state: BotState,

    /// When `true` the log scroll-area sticks to the bottom so new entries
    /// are always visible.
    auto_scroll: bool,
}

impl FisherWatchApp {
    /// Create the app with the default config and the log-channel receiver.
    pub fn new(log_rx: Receiver<String>) -> Self {
        Self {
            log_rx,
            logs: VecDeque::with_capacity(MAX_LOG_ENTRIES),
            editor: ConfigEditor::from_config(&Config::default()),
            bot_state: BotState::Idle,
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
        matches!(self.bot_state, BotState::Running { .. })
    }

    /// If the bot thread exited on its own (e.g. error), transition back to
    /// `Idle` so the UI re-enables the Start button and settings.
    fn check_bot_finished(&mut self) {
        let finished = match &self.bot_state {
            BotState::Running { handle, .. } => handle.is_finished(),
            BotState::Idle => false,
        };

        if finished {
            // Take ownership of the handle so we can join it.
            if let BotState::Running { handle, .. } =
                std::mem::replace(&mut self.bot_state, BotState::Idle)
            {
                // Join to collect any panics (logged to stderr).
                let _ = handle.join();
            }
        }
    }

    /// Spawn the bot thread with the current editor config.
    fn start_bot(&mut self) {
        let config = self.editor.to_config();
        let stop_flag = Arc::new(AtomicBool::new(false));
        let stop = stop_flag.clone();

        log::info!("Starting bot...");

        let handle = std::thread::Builder::new()
            .name("bot".into())
            .spawn(move || bot::run(config, stop))
            .expect("failed to spawn bot thread");

        self.bot_state = BotState::Running { handle, stop_flag };
    }

    /// Signal the bot thread to stop.  The actual join happens in
    /// [`check_bot_finished`] on the next frame.
    fn stop_bot(&mut self) {
        if let BotState::Running { ref stop_flag, .. } = self.bot_state {
            log::info!("Stopping bot...");
            stop_flag.store(true, Ordering::Relaxed);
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
