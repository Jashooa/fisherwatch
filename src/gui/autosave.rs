use std::time::{Duration, Instant};

use eframe::egui::{Context, RichText, Ui};

use super::theme::{AMBER, CORAL, MUTED};
use crate::settings::{Settings, SettingsStore};

const QUIET_PERIOD: Duration = Duration::from_millis(400);

struct Pending {
    edits: Settings,
    deadline: Instant,
}

impl Pending {
    fn new(settings: &Settings, now: Instant) -> Self {
        Self {
            edits: settings.clone(),
            deadline: now + QUIET_PERIOD,
        }
    }

    fn remaining(&mut self, settings: &Settings, now: Instant) -> Duration {
        if self.edits != *settings {
            self.edits.clone_from(settings);
            self.deadline = now + QUIET_PERIOD;
        }
        self.deadline.saturating_duration_since(now)
    }
}

pub(super) struct Autosave {
    store: SettingsStore,
    pending: Option<Pending>,
    error: Option<String>,
}

impl Autosave {
    pub(super) fn new(store: SettingsStore) -> Self {
        Self {
            store,
            pending: None,
            error: None,
        }
    }

    pub(super) fn update(&mut self, ctx: &Context, settings: &Settings) {
        if self.store.is_saved(settings) {
            self.pending = None;
            self.error = None;
            return;
        }
        if self.error.is_some() || settings.config.validate().is_err() {
            self.pending = None;
            return;
        }
        let now = Instant::now();
        let pending = self
            .pending
            .get_or_insert_with(|| Pending::new(settings, now));
        let remaining = pending.remaining(settings, now);
        if remaining.is_zero() {
            self.flush(settings);
        } else {
            ctx.request_repaint_after(remaining);
        }
    }

    pub(super) fn flush(&mut self, settings: &Settings) {
        if self.store.is_saved(settings) || settings.config.validate().is_err() {
            return;
        }
        self.pending = None;
        self.error = self.store.save(settings).err().map(|error| {
            let message = format!("{error:#}");
            log::error!("{message}");
            message
        });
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
        } else if !self.store.is_saved(settings) {
            ui.label(RichText::new("Unsaved").small().color(AMBER));
        } else {
            ui.label(RichText::new("Auto-save on").small().color(MUTED));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_new_edit_postpones_a_pending_save() {
        let now = Instant::now();
        let mut settings = Settings::default();
        let mut pending = Pending::new(&settings, now);
        let halfway = now + QUIET_PERIOD / 2;
        assert_eq!(pending.remaining(&settings, halfway), QUIET_PERIOD / 2);
        settings.compact = true;
        assert_eq!(pending.remaining(&settings, halfway), QUIET_PERIOD);
        assert_eq!(
            pending.remaining(&settings, now + QUIET_PERIOD),
            QUIET_PERIOD / 2
        );
        assert!(
            pending
                .remaining(&settings, halfway + QUIET_PERIOD)
                .is_zero()
        );
    }
}
