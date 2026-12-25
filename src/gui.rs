mod activity;
mod autosave;
mod bindings;
mod editor;
#[cfg(test)]
mod gestures;
mod header;
mod icons;
mod meter;
mod summary;
mod theme;

use std::time::Duration;

use crossbeam_channel::Receiver;
use eframe::egui::{self, Context, Frame, Margin, RichText, Ui};

use crate::bot::{Bot, KeyboardStatus, Mode, Snapshot, Status};
use crate::logger::Entry;
use crate::settings::{Settings, SettingsStore};
use activity::Activity;
use autosave::Autosave;
use editor::Editor;
use header::{SessionAction, Window};
use meter::Meter;

pub(crate) use header::viewport;

const LIVE_REFRESH: Duration = Duration::from_millis(50);
const IDLE_REFRESH: Duration = Duration::from_millis(500);
const LOG_CHROME: f32 = 74.0;

pub(crate) struct FisherWatchApp {
    bot: Bot,
    settings: Settings,
    autosave: Autosave,
    editor: Editor,
    meter: Meter,
    activity: Activity,
    window: Window,
}

impl FisherWatchApp {
    pub(crate) fn new(
        ctx: &Context,
        log_rx: Receiver<Entry>,
        store: SettingsStore,
        settings: Settings,
    ) -> Self {
        theme::install(ctx);
        Self {
            bot: Bot::default(),
            autosave: Autosave::new(store),
            settings,
            editor: Editor::default(),
            meter: Meter::default(),
            activity: Activity::new(log_rx),
            window: Window::default(),
        }
    }

    fn dashboard(&mut self, ui: &mut Ui, session: &Snapshot) -> bool {
        let available = ui.available_height();
        egui::ScrollArea::vertical()
            .id_salt("dashboard")
            .show(ui, |ui| {
                let top = ui.cursor().top();
                ui.spacing_mut().item_spacing.y = theme::GAP;
                let monitor = theme::card()
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 6.0;
                        self.meter
                            .show(ui, &mut self.settings.config, session, false)
                    })
                    .inner;
                if let Some(message) = self
                    .settings
                    .config
                    .validate()
                    .err()
                    .or(session.error.as_deref())
                {
                    ui.label(RichText::new(message).color(theme::CORAL).size(14.0));
                }
                ui.scope(|ui| {
                    ui.spacing_mut().item_spacing.y = 6.0;
                    summary::show(ui, session, &self.settings.config, false);
                });
                self.editor
                    .show(ui, &mut self.settings, &mut self.autosave, session);
                let log_height = available - (ui.cursor().top() - top) - LOG_CHROME;
                self.activity
                    .show(ui, &mut self.settings.auto_scroll, log_height);
                monitor
            })
            .inner
    }

    fn compact(&mut self, ui: &mut Ui, session: &Snapshot) -> bool {
        ui.spacing_mut().item_spacing.y = 4.0;
        ui.spacing_mut().interact_size.y = 20.0;
        ui.spacing_mut().button_padding.y = 3.0;
        let monitor = self
            .meter
            .show(ui, &mut self.settings.config, session, true);
        ui.separator();
        summary::show(ui, session, &self.settings.config, true);
        monitor
    }

    fn start(&mut self, mode: Mode) {
        if let Err(error) = self.bot.start(&self.settings.config, mode) {
            log::error!("Cannot start: {error:#}");
        }
    }
}

impl eframe::App for FisherWatchApp {
    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        let session = self.bot.snapshot();
        self.activity.drain();
        self.meter.update(&session);
        self.editor.capture(ctx, &mut self.settings, &session);
        let can_start = self.settings.config.validate().is_ok()
            && session.keyboard != KeyboardStatus::Unavailable;
        let requested = self
            .window
            .show(ctx, &mut self.settings, &session, can_start);
        let margin = if self.settings.compact {
            Margin::symmetric(12, 8)
        } else {
            Margin::symmetric(theme::INSET, 16)
        };
        let monitor = egui::CentralPanel::default()
            .frame(Frame::new().fill(theme::BACKGROUND).inner_margin(margin))
            .show(ctx, |ui| {
                if self.settings.compact {
                    self.compact(ui, &session)
                } else {
                    self.dashboard(ui, &session)
                }
            })
            .inner;
        match requested {
            Some(SessionAction::Stop) => self.bot.stop(),
            Some(SessionAction::StartFishing) => self.start(Mode::Fishing),
            None if monitor => self.start(Mode::Monitor),
            None => {}
        }
        self.autosave.update(ctx, &self.settings);
        let idle = requested.is_none() && !monitor && session.status == Status::Stopped;
        ctx.request_repaint_after(if idle { IDLE_REFRESH } else { LIVE_REFRESH });
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.bot.stop();
        self.autosave.flush(&self.settings);
    }
}
