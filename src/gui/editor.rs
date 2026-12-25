use std::ops::RangeInclusive;
use std::time::Duration;

use eframe::egui::{self, Context, DragValue, RichText, Ui, vec2};

use super::autosave::Autosave;
use super::bindings::Bindings;
use super::theme::{self, AMBER, MINT, MUTED, SOFT};
use crate::bot::{Mode, Snapshot, Status};
use crate::config::{
    CAST_MS, COOLDOWN_MS, Config, DB_RANGE, LISTEN_MS, LURE_SECS, POST_LURE_SECS, REACT_MS,
    RECAST_MS,
};
use crate::settings::Settings;

#[derive(Clone, Copy, Default, PartialEq, Eq, Hash)]
enum Tab {
    #[default]
    Keybinds,
    Audio,
    Timing,
    Lure,
}

#[derive(Default)]
pub(super) struct Editor {
    tab: Tab,
    bindings: Bindings,
}

impl Editor {
    pub(super) fn capture(&mut self, ctx: &Context, settings: &mut Settings, session: &Snapshot) {
        if settings.compact || self.tab != Tab::Keybinds || session.mode == Some(Mode::Fishing) {
            self.bindings.cancel();
        } else {
            self.bindings.capture(ctx, &mut settings.config);
        }
    }

    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        settings: &mut Settings,
        autosave: &mut Autosave,
        session: &Snapshot,
    ) {
        let fishing = session.mode == Some(Mode::Fishing);
        theme::card().show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                ui.spacing_mut().button_padding.x = 9.0;
                for (tab, title) in [
                    (Tab::Keybinds, "Keybinds"),
                    (Tab::Audio, "Audio"),
                    (Tab::Timing, "Timing"),
                    (Tab::Lure, "Lure"),
                ] {
                    let selected = tab == self.tab;
                    let text = RichText::new(title).color(if selected { MINT } else { SOFT });
                    if ui.selectable_label(selected, text).clicked() {
                        self.tab = tab;
                        self.bindings.cancel();
                    }
                }
                theme::right(ui, |ui| {
                    if fishing {
                        ui.label(RichText::new("Locked").color(AMBER).small())
                            .on_hover_text("Stop fishing to edit settings");
                    } else {
                        autosave.status(ui, settings);
                    }
                });
            });
            ui.separator();
            ui.push_id(self.tab, |ui| {
                ui.set_min_height(98.0);
                if fishing {
                    ui.disable();
                }
                match self.tab {
                    Tab::Keybinds => self.bindings.show(ui, &mut settings.config),
                    Tab::Audio => {
                        audio(ui, &mut settings.config, session.status == Status::Stopped)
                    }
                    Tab::Timing => timing(ui, &mut settings.config),
                    Tab::Lure => lure(ui, &mut settings.config),
                }
            });
        });
    }
}

fn audio(ui: &mut Ui, config: &mut Config, can_change_target: bool) {
    ui.horizontal(|ui| {
        ui.label("App name match");
        let edit = egui::TextEdit::singleline(&mut config.app_name_match)
            .desired_width(ui.available_width())
            .margin(egui::Margin::symmetric(9, 6));
        ui.add_enabled(can_change_target, edit)
            .on_disabled_hover_text("Stop monitoring to select another application");
    });
    ui.columns(2, |cols| {
        row(&mut cols[0], "Threshold", |ui| {
            ui.add(
                DragValue::new(&mut config.db_threshold)
                    .range(DB_RANGE)
                    .speed(0.5)
                    .fixed_decimals(1)
                    .suffix(" dBFS"),
            );
        });
        row(&mut cols[1], "Cooldown", |ui| {
            milliseconds(ui, &mut config.detection_cooldown, COOLDOWN_MS, 50)
        });
    });
    hint(
        ui,
        "Drag the meter to adjust the threshold. Lower values detect quieter splashes.",
    );
}

fn timing(ui: &mut Ui, config: &mut Config) {
    ui.columns(2, |cols| {
        row(&mut cols[0], "Cast delay", |ui| {
            milliseconds(ui, &mut config.cast_delay, CAST_MS, 50)
        });
        row(&mut cols[1], "Listen timeout", |ui| {
            milliseconds(ui, &mut config.listen_timeout, LISTEN_MS, 500)
        });
    });
    range_row(
        ui,
        "React delay",
        &mut config.react_delay_min,
        &mut config.react_delay_max,
        REACT_MS,
        10,
    );
    range_row(
        ui,
        "Recast delay",
        &mut config.recast_delay_min,
        &mut config.recast_delay_max,
        RECAST_MS,
        50,
    );
}

fn lure(ui: &mut Ui, config: &mut Config) {
    ui.checkbox(&mut config.lure_enabled, "Automatically refresh the lure");
    ui.add_enabled_ui(config.lure_enabled, |ui| {
        ui.columns(2, |cols| {
            row(&mut cols[0], "Lure duration", |ui| {
                seconds(ui, &mut config.lure_duration, LURE_SECS, 10)
            });
            row(&mut cols[1], "Post-lure delay", |ui| {
                seconds(ui, &mut config.post_lure_delay, POST_LURE_SECS, 1)
            });
        });
    });
    hint(
        ui,
        "The post-lure delay starts after the five-second cast on the rod.",
    );
}

fn hint(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).color(MUTED).small());
}

fn row(ui: &mut Ui, label: &str, widget: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.label(label);
        theme::right(ui, widget);
    });
}

fn range_row(
    ui: &mut Ui,
    label: &str,
    min: &mut Duration,
    max: &mut Duration,
    range: RangeInclusive<u64>,
    speed: u32,
) {
    row(ui, label, |ui| {
        milliseconds(ui, max, range.clone(), speed);
        hint(ui, "max");
        ui.add_space(6.0);
        milliseconds(ui, min, range, speed);
        hint(ui, "min");
    });
}

fn seconds(ui: &mut Ui, duration: &mut Duration, range: RangeInclusive<u64>, speed: u32) {
    let mut value = duration.as_secs();
    if number(ui, &mut value, range, speed, " s") {
        *duration = Duration::from_secs(value);
    }
}

fn milliseconds(ui: &mut Ui, duration: &mut Duration, range: RangeInclusive<u64>, speed: u32) {
    let mut value = duration.as_millis() as u64;
    if number(ui, &mut value, range, speed, " ms") {
        *duration = Duration::from_millis(value);
    }
}

fn number(
    ui: &mut Ui,
    value: &mut u64,
    range: RangeInclusive<u64>,
    speed: u32,
    unit: &str,
) -> bool {
    ui.add_sized(
        vec2(96.0, 29.0),
        DragValue::new(value).range(range).speed(speed).suffix(unit),
    )
    .changed()
}
