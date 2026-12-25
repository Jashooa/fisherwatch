use std::collections::VecDeque;

use crossbeam_channel::Receiver;
use eframe::egui::{self, Label, RichText, ScrollArea, Ui};

use super::theme::{self, AMBER, BLUE, CORAL, MINT, MUTED, SOFT};
use crate::logger::{Entry, Kind};

const CAPACITY: usize = 1000;
const MIN_LOG_HEIGHT: f32 = 90.0;

pub(super) struct Activity {
    incoming: Receiver<Entry>,
    entries: VecDeque<Entry>,
}

impl Activity {
    pub(super) fn new(incoming: Receiver<Entry>) -> Self {
        Self {
            incoming,
            entries: VecDeque::with_capacity(CAPACITY),
        }
    }

    pub(super) fn drain(&mut self) {
        for entry in self.incoming.try_iter() {
            if self.entries.len() == CAPACITY {
                self.entries.pop_front();
            }
            self.entries.push_back(entry);
        }
    }

    pub(super) fn show(&mut self, ui: &mut Ui, auto_scroll: &mut bool, height: f32) {
        theme::card().show(ui, |ui| {
            let mut jump = false;
            ui.horizontal(|ui| {
                ui.label(theme::title("Activity"));
                theme::right(ui, |ui| {
                    if ui
                        .add_enabled(!self.entries.is_empty(), egui::Button::new("Clear"))
                        .clicked()
                    {
                        self.entries.clear();
                    }
                    jump = ui.checkbox(auto_scroll, "Auto-scroll").changed() && *auto_scroll;
                });
            });
            ui.separator();
            ui.spacing_mut().item_spacing.y = 5.0;
            let row_height = ui.text_style_height(&egui::TextStyle::Monospace);
            ui.spacing_mut().interact_size.y = row_height;
            let mut scroll = ScrollArea::both()
                .id_salt("activity")
                .auto_shrink([false, false])
                .max_height(height.max(MIN_LOG_HEIGHT))
                .stick_to_bottom(*auto_scroll);
            if jump {
                scroll = scroll.vertical_scroll_offset(
                    self.entries.len() as f32 * (row_height + ui.spacing().item_spacing.y),
                );
            }
            scroll.show_rows(ui, row_height, self.entries.len(), |ui, rows| {
                for index in rows {
                    let entry = &self.entries[index];
                    let color = match entry.kind {
                        Kind::Info => SOFT,
                        Kind::Phase => BLUE,
                        Kind::Splash => MINT,
                        Kind::Warning => AMBER,
                        Kind::Error => CORAL,
                    };
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&entry.time).monospace().color(MUTED));
                        theme::dot(ui, color);
                        ui.add(
                            Label::new(RichText::new(&entry.message).monospace().color(color))
                                .extend(),
                        );
                    });
                }
            });
        });
    }
}
