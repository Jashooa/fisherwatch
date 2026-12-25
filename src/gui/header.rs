use eframe::egui::{
    self, Button, Color32, Context, Frame, Margin, RichText, Stroke, Vec2, ViewportBuilder,
    ViewportCommand, WindowLevel, vec2,
};

use super::icons::{self, Icon};
use super::theme::{self, AMBER, BACKGROUND, BLUE, CORAL, INSET, MINT, MUTED, PANEL, TEXT};
use crate::bot::{Mode, Phase, Snapshot, Status};
use crate::settings::Settings;

const NORMAL_SIZE: Vec2 = vec2(700.0, 810.0);
const NORMAL_MIN: Vec2 = vec2(520.0, 420.0);
const COMPACT_SIZE: Vec2 = vec2(412.0, 196.0);
const COMPACT_MIN: Vec2 = vec2(376.0, 190.0);

fn level(pinned: bool) -> WindowLevel {
    if pinned {
        WindowLevel::AlwaysOnTop
    } else {
        WindowLevel::Normal
    }
}

pub(crate) fn viewport(settings: &Settings) -> ViewportBuilder {
    ViewportBuilder::default()
        .with_inner_size(if settings.compact {
            COMPACT_SIZE
        } else {
            NORMAL_SIZE
        })
        .with_min_inner_size(if settings.compact {
            COMPACT_MIN
        } else {
            NORMAL_MIN
        })
        .with_window_level(level(settings.always_on_top))
}

pub(super) struct Window {
    normal_size: Vec2,
    was_maximized: bool,
}

impl Default for Window {
    fn default() -> Self {
        Self {
            normal_size: NORMAL_SIZE,
            was_maximized: false,
        }
    }
}

impl Window {
    fn toggle_compact(&mut self, ctx: &Context, compact: &mut bool) {
        *compact = !*compact;
        if *compact {
            self.was_maximized = ctx.input(|input| input.viewport().maximized == Some(true));
            if self.was_maximized {
                ctx.send_viewport_cmd(ViewportCommand::Maximized(false));
            } else {
                self.normal_size = ctx.screen_rect().size();
            }
            ctx.send_viewport_cmd(ViewportCommand::MinInnerSize(COMPACT_MIN));
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(COMPACT_SIZE));
        } else {
            ctx.send_viewport_cmd(ViewportCommand::MinInnerSize(NORMAL_MIN));
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(self.normal_size));
            if self.was_maximized {
                ctx.send_viewport_cmd(ViewportCommand::Maximized(true));
            }
        }
    }

    pub(super) fn show(
        &mut self,
        ctx: &Context,
        settings: &mut Settings,
        session: &Snapshot,
        can_start: bool,
    ) -> bool {
        let compact = settings.compact;
        let margin = if compact {
            Margin::symmetric(12, 8)
        } else {
            Margin::symmetric(INSET, 12)
        };
        let frame = Frame::new().fill(PANEL).inner_margin(margin);
        let mut toggle = false;
        egui::TopBottomPanel::top("header")
            .frame(frame)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.set_height(if compact { 30.0 } else { 36.0 });
                    if !compact {
                        icons::logo(ui);
                        ui.label(RichText::new("fisherwatch").size(23.0).color(TEXT).strong());
                        ui.add_space(6.0);
                    }
                    let (label, color) = status(session);
                    theme::dot(ui, color);
                    ui.label(RichText::new(label).size(14.0).color(color));
                    theme::right(ui, |ui| {
                        let idle = session.status == Status::Stopped;
                        let (text, fill) = if idle {
                            ("Start", MINT)
                        } else {
                            ("Stop", CORAL)
                        };
                        let button = Button::new(RichText::new(text).strong().color(BACKGROUND))
                            .min_size(if compact {
                                vec2(65.0, 29.0)
                            } else {
                                vec2(94.0, 35.0)
                            })
                            .fill(fill)
                            .stroke(Stroke::NONE)
                            .corner_radius(8);
                        let enabled = if idle {
                            can_start
                        } else {
                            session.status != Status::Stopping
                        };
                        let response = ui.add_enabled(enabled, button);
                        toggle = response.clicked();
                        response.on_hover_text(if idle {
                            "Start fishing"
                        } else if session.mode == Some(Mode::Monitor) {
                            "Stop monitoring"
                        } else {
                            "Stop fishing"
                        });
                        if icons::button(ui, Icon::Pin, settings.always_on_top, "Always on top") {
                            settings.always_on_top = !settings.always_on_top;
                            ctx.send_viewport_cmd(ViewportCommand::WindowLevel(level(
                                settings.always_on_top,
                            )));
                        }
                        let (icon, hint) = if compact {
                            (Icon::Expand, "Show full dashboard")
                        } else {
                            (Icon::Compact, "Compact mode")
                        };
                        if icons::button(ui, icon, false, hint) {
                            self.toggle_compact(ctx, &mut settings.compact);
                        }
                    });
                });
            });
        toggle
    }
}

fn status(session: &Snapshot) -> (&'static str, Color32) {
    match session.status {
        Status::Stopped if session.error.is_some() => ("Session failed", CORAL),
        Status::Stopped => ("Stopped", MUTED),
        Status::Stopping => ("Stopping", AMBER),
        Status::WaitingForAudio => ("Waiting for audio", AMBER),
        Status::Running => match session.phase {
            Phase::Starting => ("Focus the game", AMBER),
            Phase::ApplyingLure => ("Applying lure", BLUE),
            Phase::Casting => ("Casting", BLUE),
            Phase::Listening => ("Listening", MINT),
            Phase::Reacting => ("Splash detected", MINT),
            Phase::Recasting => ("Recasting", BLUE),
            Phase::Monitoring => ("Monitoring", MINT),
            Phase::Idle => ("Starting", AMBER),
        },
    }
}
