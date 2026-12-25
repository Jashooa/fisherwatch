use std::time::{Duration, Instant};

use eframe::egui::{self, Align2, FontId, Pos2, Rect, RichText, Sense, Stroke, Ui, pos2, vec2};

use super::icons;
use super::theme::{self, AMBER, BLUE, BORDER, CORAL, MINT, MUTED, SOFT, TEXT};
use crate::bot::{AudioStatus, KeyboardStatus, Mode, Snapshot, Status};
use crate::config::{Config, DB_RANGE};

const SAMPLE_HOLD: Duration = Duration::from_millis(250);
const DB_STEP: f32 = 0.5;
const SEGMENTS: usize = 60;

#[derive(Default)]
pub(super) struct Meter {
    latest: Option<(Instant, f32)>,
    peak: Option<f32>,
}

impl Meter {
    pub(super) fn update(&mut self, session: &Snapshot) {
        if session.audio != AudioStatus::Connected {
            self.latest = None;
            self.peak = None;
        } else if let Some(db) = session.level_db {
            self.latest = Some((Instant::now(), db));
            self.peak = Some(self.peak.map_or(db, |peak| peak.max(db)));
        } else if self
            .latest
            .is_some_and(|(at, _)| at.elapsed() >= SAMPLE_HOLD)
        {
            self.latest = None;
        }
    }

    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        config: &mut Config,
        session: &Snapshot,
        compact: bool,
    ) -> bool {
        let idle = session.status == Status::Stopped;
        let editable = idle || session.mode == Some(Mode::Monitor);
        let db = self.latest.map(|(_, db)| db);
        let mut monitor = false;
        ui.horizontal(|ui| {
            if !compact {
                icons::bars(ui);
                ui.label(theme::title("Audio level"));
            }
            if idle {
                let button = egui::Button::new(RichText::new("Monitor audio").color(BLUE));
                monitor = ui
                    .push_id("monitor", |ui| {
                        ui.add_enabled(config.validate().is_ok(), button)
                    })
                    .inner
                    .on_hover_text("Check the game audio without sending any keys")
                    .clicked();
            } else if let Some(peak) = self.peak {
                let text = RichText::new(format!("Peak {}", level(peak)))
                    .size(13.0)
                    .color(SOFT);
                if ui.button(text).on_hover_text("Reset peak level").clicked() {
                    self.peak = None;
                }
            } else if compact {
                ui.label("Audio level");
            }
            theme::right(ui, |ui| {
                ui.label(RichText::new("dBFS").size(13.0).color(MUTED));
                let color = if db.is_some_and(|db| db >= config.db_threshold) {
                    AMBER
                } else {
                    TEXT
                };
                ui.label(
                    RichText::new(db.map_or_else(|| "—".to_owned(), level))
                        .monospace()
                        .size(if compact { 17.0 } else { 21.0 })
                        .color(color),
                );
            });
        });
        scale(ui, db, &mut config.db_threshold, editable, compact);
        diagnostics(ui, session, &config.app_name_match, compact);
        monitor
    }
}

fn level(value: f32) -> String {
    if value == f32::NEG_INFINITY {
        "−∞".to_owned()
    } else {
        format!("{value:.1}")
    }
}

fn fraction(db: f32) -> f32 {
    egui::remap_clamp(db, DB_RANGE, 0.0..=1.0)
}

fn threshold_at(fraction: f32) -> f32 {
    let db = egui::remap_clamp(fraction, 0.0..=1.0, DB_RANGE);
    (db / DB_STEP).round() * DB_STEP
}

pub(super) fn scale(
    ui: &mut Ui,
    db: Option<f32>,
    threshold: &mut f32,
    editable: bool,
    compact: bool,
) {
    let sense = if editable {
        Sense::click_and_drag()
    } else {
        Sense::hover()
    };
    let height = if compact { 32.0 } else { 43.0 };
    let (area, response) = ui.allocate_exact_size(vec2(ui.available_width(), height), sense);
    let track = Rect::from_min_size(
        area.min + vec2(0.0, 5.0),
        vec2(area.width(), if compact { 7.0 } else { 13.0 }),
    );
    if editable {
        if let Some(pointer) = response.interact_pointer_pos().filter(|_| {
            let primary = egui::PointerButton::Primary;
            response.clicked() || response.dragged_by(primary) || response.drag_stopped_by(primary)
        }) {
            *threshold = threshold_at((pointer.x - track.left()) / track.width());
        }
        response
            .on_hover_cursor(egui::CursorIcon::ResizeHorizontal)
            .on_hover_text("Click or drag to set the splash threshold");
    }
    let meter = db.map_or(0.0, fraction);
    let marker = fraction(*threshold);
    let step = track.width() / SEGMENTS as f32;
    let painter = ui.painter();
    for index in 0..SEGMENTS {
        let pos = index as f32 / SEGMENTS as f32;
        let color = if pos >= meter {
            BORDER
        } else if pos >= marker {
            AMBER
        } else {
            MINT
        };
        let min = track.min + vec2(index as f32 * step, 0.0);
        painter.rect_filled(
            Rect::from_min_size(min, vec2((step - 2.0).max(1.0), track.height())),
            2,
            color,
        );
    }
    let x = track.left() + marker * track.width();
    painter.line_segment(
        [pos2(x, area.top()), pos2(x, track.bottom() + 4.0)],
        Stroke::new(2.0, AMBER),
    );
    let label = if compact {
        format!("{threshold:.1} dB")
    } else {
        format!("{threshold:.1} threshold")
    };
    let font = FontId::proportional(12.0);
    let galley = painter.layout_no_wrap(label, font.clone(), AMBER);
    let left = (x - galley.size().x / 2.0)
        .max(track.left())
        .min(track.right() - galley.size().x);
    let label_rect =
        Rect::from_min_size(pos2(left, area.bottom() - galley.size().y), galley.size());
    painter.galley(label_rect.min, galley, AMBER);
    for (tick, label, align) in [
        (-60.0, "−60", Align2::LEFT_BOTTOM),
        (-40.0, "−40", Align2::CENTER_BOTTOM),
        (-20.0, "−20", Align2::CENTER_BOTTOM),
        (0.0, "0", Align2::RIGHT_BOTTOM),
    ] {
        let p = Pos2::new(track.left() + fraction(tick) * track.width(), area.bottom());
        if !label_rect.expand(22.0).contains(p) {
            painter.text(p, align, label, font.clone(), MUTED);
        }
    }
}

fn diagnostics(ui: &mut Ui, session: &Snapshot, target: &str, compact: bool) {
    let (audio, color) = match session.audio {
        AudioStatus::Idle => ("Idle", MUTED),
        AudioStatus::Searching => ("Searching", AMBER),
        AudioStatus::Connected => ("Connected", MINT),
        AudioStatus::Failed => ("Failed", CORAL),
    };
    let (keyboard, key_color) = match session.keyboard {
        KeyboardStatus::Available => ("Ready", MINT),
        KeyboardStatus::Unavailable => ("No access", CORAL),
        KeyboardStatus::Active => ("Active", MINT),
        KeyboardStatus::Failed => ("Failed", CORAL),
    };
    let size = if compact { 12.0 } else { 13.5 };
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        theme::dot(ui, color);
        ui.label(RichText::new("Game audio").color(MUTED).size(size));
        ui.label(RichText::new(audio).color(color).size(size))
            .on_hover_text(format!("PipeWire playback matching ‘{target}’"));
        theme::right(ui, |ui| {
            ui.label(RichText::new(keyboard).color(key_color).size(size))
                .on_hover_text("Virtual keyboard requires read and write access to /dev/uinput");
            ui.label(RichText::new("Keyboard").color(MUTED).size(size));
            theme::dot(ui, key_color);
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marker_stays_aligned_at_edges_and_during_half_db_edits() {
        assert_eq!(fraction(f32::NEG_INFINITY), 0.0);
        assert_eq!(threshold_at(-0.2), -60.0);
        assert_eq!(threshold_at(1.2), 0.0);
        assert_eq!(threshold_at(0.6), -24.0);
        assert_eq!(threshold_at(fraction(-23.5)), -23.5);
    }
}
