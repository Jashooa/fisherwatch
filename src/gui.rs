use std::collections::VecDeque;
use std::time::Duration;

use crossbeam_channel::Receiver;
use eframe::egui::{self, Ui};

use crate::bot::{Bot, Status};
use crate::config::Config;
use crate::config_editor;

const MAX_LOG_ENTRIES: usize = 1_000;
const REFRESH_INTERVAL: Duration = Duration::from_millis(100);

pub(crate) struct FisherWatchApp {
    log_rx: Receiver<String>,
    logs: VecDeque<String>,
    config: Config,
    bot: Bot,
    auto_scroll: bool,
}

impl FisherWatchApp {
    pub(crate) fn new(log_rx: Receiver<String>) -> Self {
        Self {
            log_rx,
            logs: VecDeque::with_capacity(MAX_LOG_ENTRIES),
            config: Config::default(),
            bot: Bot::default(),
            auto_scroll: true,
        }
    }

    fn drain_logs(&mut self) {
        for line in self.log_rx.try_iter() {
            if self.logs.len() == MAX_LOG_ENTRIES {
                self.logs.pop_front();
            }
            self.logs.push_back(line);
        }
    }

    fn header(&mut self, ui: &mut Ui, status: Status) {
        let validation = self.config.validate();
        ui.horizontal(|ui| {
            ui.heading("fisherwatch");
            ui.with_layout(
                egui::Layout::right_to_left(egui::Align::Center),
                |ui| match status {
                    Status::Stopped => {
                        let start = ui.add_enabled(validation.is_ok(), egui::Button::new("Start"));
                        if start.clicked() {
                            self.bot.start(&self.config).unwrap_or_else(|error| {
                                log::error!("Cannot start: {error:#}");
                            });
                        }
                        ui.weak("Stopped");
                    }
                    Status::WaitingForAudio | Status::Running => {
                        if ui.button("Stop").clicked() {
                            self.bot.stop();
                        }
                        if status == Status::WaitingForAudio {
                            ui.label("Waiting for audio");
                        } else {
                            ui.colored_label(egui::Color32::from_rgb(80, 200, 80), "Running");
                        }
                    }
                    Status::Stopping => {
                        ui.add_enabled(false, egui::Button::new("Stopping…"));
                    }
                },
            );
        });
        if let Err(message) = validation {
            ui.colored_label(ui.visuals().error_fg_color, message);
        }
    }

    fn log_view(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.heading("Log");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.checkbox(&mut self.auto_scroll, "Auto-scroll");
                if ui.button("Clear").clicked() {
                    self.logs.clear();
                }
            });
        });

        let row_height = ui.text_style_height(&egui::TextStyle::Monospace);
        egui::ScrollArea::both()
            .id_salt("log")
            .auto_shrink(false)
            .stick_to_bottom(self.auto_scroll)
            .show_rows(ui, row_height, self.logs.len(), |ui, rows| {
                for index in rows {
                    let text = egui::RichText::new(&self.logs[index]).monospace();
                    ui.add(egui::Label::new(text).extend());
                }
            });
    }
}

impl eframe::App for FisherWatchApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let status = self.bot.status();
        self.drain_logs();
        egui::TopBottomPanel::top("header").show(ctx, |ui| self.header(ui, status));
        egui::CentralPanel::default().show(ctx, |ui| {
            egui::CollapsingHeader::new("Settings").show(ui, |ui| {
                egui::ScrollArea::both()
                    .id_salt("settings_scroll")
                    .max_height(ui.available_height() * 0.7)
                    .show(ui, |ui| {
                        ui.add_enabled_ui(status == Status::Stopped, |ui| {
                            config_editor::show(ui, &mut self.config);
                        });
                    });
            });
            ui.separator();
            self.log_view(ui);
        });
        ctx.request_repaint_after(REFRESH_INTERVAL);
    }
}
