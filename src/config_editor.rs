use std::ops::RangeInclusive;
use std::time::Duration;

use eframe::egui::{self, Ui};
use evdev::KeyCode;

use crate::config::Config;
use crate::keys::{SELECTABLE_KEYS, key_label};

pub(crate) fn show(ui: &mut Ui, config: &mut Config) {
    egui::Grid::new("settings")
        .num_columns(2)
        .spacing([12.0, 6.0])
        .show(ui, |ui| {
            key_row(ui, "Cast key:", &mut config.cast_key);
            key_row(ui, "Interact key:", &mut config.interact_key);

            ui.label("Lure refresh:");
            ui.checkbox(&mut config.lure_enabled, "Enabled");
            ui.end_row();
            if config.lure_enabled {
                key_row(ui, "Lure key:", &mut config.lure_key);
                key_row(ui, "Fishing rod key:", &mut config.fishing_rod_key);
                ui.label("Lure duration:");
                seconds(ui, &mut config.lure_duration, 1..=86_400, 10);
                ui.end_row();
                ui.label("Post-lure delay:");
                seconds(ui, &mut config.post_lure_delay, 0..=60, 1)
                    .on_hover_text("Extra wait after the five-second lure cast.");
                ui.end_row();
            }

            ui.label("dB threshold:");
            ui.add(
                egui::DragValue::new(&mut config.db_threshold)
                    .speed(0.5)
                    .range(-60.0..=0.0)
                    .suffix(" dBFS"),
            )
            .on_hover_text("Lower the threshold to detect quieter splashes.");
            ui.end_row();
            ui.label("Cast delay:");
            milliseconds(ui, &mut config.cast_delay, 0..=10_000, 50);
            ui.end_row();
            ui.label("Listen timeout:");
            milliseconds(ui, &mut config.listen_timeout, 1_000..=120_000, 500);
            ui.end_row();
            ui.label("React delay:");
            ui.horizontal(|ui| {
                milliseconds(ui, &mut config.react_delay_min, 0..=5_000, 10);
                ui.label("–");
                milliseconds(ui, &mut config.react_delay_max, 0..=5_000, 10);
            });
            ui.end_row();
            ui.label("Recast delay:");
            ui.horizontal(|ui| {
                milliseconds(ui, &mut config.recast_delay_min, 0..=10_000, 50);
                ui.label("–");
                milliseconds(ui, &mut config.recast_delay_max, 0..=10_000, 50);
            });
            ui.end_row();
            ui.label("Detection cooldown:");
            milliseconds(ui, &mut config.detection_cooldown, 0..=5_000, 50);
            ui.end_row();
            ui.label("App name match:");
            ui.text_edit_singleline(&mut config.app_name_match);
            ui.end_row();
        });
}

fn key_row(ui: &mut Ui, label: &str, selected: &mut KeyCode) {
    ui.label(label);
    egui::ComboBox::from_id_salt(label)
        .selected_text(key_label(*selected))
        .show_ui(ui, |ui| {
            for &key in SELECTABLE_KEYS {
                ui.selectable_value(selected, key, key_label(key));
            }
        });
    ui.end_row();
}

fn seconds(
    ui: &mut Ui,
    duration: &mut Duration,
    range: RangeInclusive<u64>,
    speed: u32,
) -> egui::Response {
    let mut seconds = duration.as_secs();
    let response = ui.add(
        egui::DragValue::new(&mut seconds)
            .range(range)
            .speed(speed)
            .suffix(" s"),
    );
    if response.changed() {
        *duration = Duration::from_secs(seconds);
    }
    response
}

fn milliseconds(ui: &mut Ui, duration: &mut Duration, range: RangeInclusive<u64>, speed: u32) {
    let mut millis = duration.as_millis() as u64;
    if ui
        .add(
            egui::DragValue::new(&mut millis)
                .range(range)
                .speed(speed)
                .suffix(" ms"),
        )
        .changed()
    {
        *duration = Duration::from_millis(millis);
    }
}
