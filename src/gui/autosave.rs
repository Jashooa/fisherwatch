use std::time::{Duration, Instant};

use eframe::egui::{Context, RichText, Ui};

use super::theme::{AMBER, CORAL, MUTED};
use crate::settings::{Settings, SettingsStore};

const QUIET_PERIOD: Duration = Duration::from_millis(400);

pub(super) struct Autosave {
    store: SettingsStore,
    saved: Settings,
    deadline: Option<Instant>,
    error: Option<String>,
}

impl Autosave {
    pub(super) fn new(store: SettingsStore, settings: &Settings) -> Self {
        Self {
            store,
            saved: settings.clone(),
            deadline: None,
            error: None,
        }
    }

    pub(super) fn update(&mut self, ctx: &Context, settings: &Settings) {
        if *settings == self.saved {
            self.deadline = None;
            self.error = None;
            return;
        }
        if self.error.is_some() || settings.config.validate().is_err() {
            return;
        }
        let now = Instant::now();
        let deadline = self.deadline.get_or_insert(now + QUIET_PERIOD);
        if ctx.input(|input| {
            input.pointer.any_down()
                || !input.keys_down.is_empty()
                || input
                    .events
                    .iter()
                    .any(|e| matches!(e, eframe::egui::Event::Text(_)))
        }) {
            *deadline = now + QUIET_PERIOD;
        }
        if now >= *deadline {
            self.flush(settings);
        } else {
            ctx.request_repaint_after(*deadline - now);
        }
    }

    pub(super) fn flush(&mut self, settings: &Settings) {
        if self.saved == *settings || settings.config.validate().is_err() {
            return;
        }
        self.deadline = None;
        match self.store.save(settings) {
            Ok(()) => {
                self.saved.clone_from(settings);
                self.error = None;
            }
            Err(error) => {
                let message = format!("{error:#}");
                log::error!("{message}");
                self.error = Some(message);
            }
        }
    }

    pub(super) fn status(&mut self, ui: &mut Ui, settings: &Settings) {
        if let Some(error) = &self.error {
            if ui
                .button(RichText::new("Retry save").color(CORAL))
                .on_hover_text(error)
                .clicked()
            {
                self.flush(settings);
            }
        } else if *settings != self.saved {
            ui.label(RichText::new("Unsaved").small().color(AMBER));
        } else {
            ui.label(RichText::new("Auto-save on").small().color(MUTED));
        }
    }
}
