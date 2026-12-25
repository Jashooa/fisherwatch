use std::time::{Duration, Instant};

use eframe::egui::{self, Align2, FontId, Rect, RichText, Sense, Ui, vec2};

use super::icons;
use super::theme::{self, AMBER, BLUE, BORDER, MINT, MUTED, PANEL, TEXT};
use crate::bot::Snapshot;
use crate::config::Config;

#[derive(Debug, PartialEq)]
enum Lure {
    Off,
    Due,
    Applying(Duration),
    Active(Duration),
}

impl Lure {
    fn at(config: &Config, completion: Option<Instant>, now: Instant) -> Self {
        if !config.lure_enabled {
            return Self::Off;
        }
        let Some(completion) = completion else {
            return Self::Due;
        };
        if now < completion {
            return Self::Applying(completion - now);
        }
        let remaining = config.lure_duration.saturating_sub(now - completion);
        if remaining.is_zero() {
            Self::Due
        } else {
            Self::Active(remaining)
        }
    }

    fn label(&self, compact: bool) -> String {
        match self {
            Self::Off => "Off".into(),
            Self::Due if compact => "Due".into(),
            Self::Due => "Ready for next cast".into(),
            Self::Applying(time) => format!("Applying · {}s", time.as_secs_f32().ceil()),
            Self::Active(time) => {
                let seconds = time.as_secs() + u64::from(time.subsec_nanos() != 0);
                let clock = if seconds >= 3600 {
                    format!(
                        "{}:{:02}:{:02}",
                        seconds / 3600,
                        seconds / 60 % 60,
                        seconds % 60
                    )
                } else {
                    format!("{}:{:02}", seconds / 60, seconds % 60)
                };
                if compact {
                    clock
                } else {
                    format!("{clock} remaining")
                }
            }
        }
    }
}

pub(super) fn show(ui: &mut Ui, session: &Snapshot, config: &Config, compact: bool) {
    let lure = Lure::at(config, session.lure_completed_at, Instant::now());
    let counters = [
        ("Casts", session.casts, BLUE),
        ("Splashes", session.splashes, MINT),
        ("Timeouts", session.timeouts, AMBER),
    ];
    if compact {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            for (label, count, color) in counters {
                ui.label(RichText::new(label).size(12.0).color(MUTED));
                ui.label(RichText::new(count.to_string()).size(13.0).color(color));
            }
            theme::right(ui, |ui| {
                ui.label(RichText::new(lure.label(true)).size(12.0).color(BLUE));
                ui.label(RichText::new("Lure").size(12.0).color(MUTED));
            });
        });
    } else {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = theme::GAP;
            let width = (ui.available_width() - theme::GAP * 2.0) / 3.0;
            for (index, (label, count, color)) in counters.into_iter().enumerate() {
                let (rect, response) = ui.allocate_exact_size(vec2(width, 78.0), Sense::hover());
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(
                        egui::WidgetType::Label,
                        true,
                        format!("{label}: {count}"),
                    )
                });
                let painter = ui.painter();
                painter.rect(
                    rect,
                    12,
                    PANEL,
                    egui::Stroke::new(1.0, BORDER),
                    egui::StrokeKind::Inside,
                );
                let origin = rect.left_top() + vec2(16.0, 11.0);
                painter.text(
                    origin,
                    Align2::LEFT_TOP,
                    label,
                    FontId::proportional(14.0),
                    MUTED,
                );
                painter.text(
                    origin + vec2(0.0, 20.0),
                    Align2::LEFT_TOP,
                    count,
                    FontId::proportional(29.0),
                    TEXT,
                );
                let center = rect.right_center() - vec2(32.0, 0.0);
                painter.circle_filled(center, 18.0, color.gamma_multiply(0.10));
                match index {
                    0 => icons::hook(painter, center, color),
                    1 => {
                        icons::wave(painter, center - vec2(0.0, 3.5), color);
                        icons::wave(painter, center + vec2(0.0, 3.5), color);
                    }
                    _ => icons::clock(painter, center, color),
                }
            }
        });
        ui.horizontal(|ui| {
            let label = match lure {
                Lure::Active(_) => "Lure active",
                _ => "Lure refresh",
            };
            ui.label(RichText::new(label).color(TEXT).size(15.0));
            theme::right(ui, |ui| {
                let color = match lure {
                    Lure::Off => MUTED,
                    Lure::Applying(_) => AMBER,
                    _ => BLUE,
                };
                ui.label(RichText::new(lure.label(false)).color(color).size(14.0));
            });
        });
    }
    let height = if compact { 3.0 } else { 5.0 };
    let (track, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    ui.painter().rect_filled(track, 3, BORDER);
    if let Lure::Active(remaining) = lure {
        let width = track.width() * remaining.div_duration_f32(config.lure_duration);
        ui.painter()
            .rect_filled(Rect::from_min_size(track.min, vec2(width, height)), 3, BLUE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn time_before_completion_does_not_consume_active_time() {
        let mut config = Config {
            lure_duration: Duration::from_secs(90),
            ..Config::default()
        };
        let now = Instant::now();
        let completion = now + Duration::from_secs(5);
        let state = |config: &Config, time| Lure::at(config, Some(completion), time);
        assert_eq!(state(&config, now), Lure::Applying(Duration::from_secs(5)));
        assert_eq!(
            state(&config, completion),
            Lure::Active(config.lure_duration)
        );
        let expires = completion + config.lure_duration;
        assert_eq!(
            state(&config, expires - Duration::from_millis(1)).label(true),
            "0:01"
        );
        assert_eq!(state(&config, expires), Lure::Due);
        config.lure_enabled = false;
        assert_eq!(state(&config, completion), Lure::Off);
    }
}
