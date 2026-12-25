use eframe::egui::{self, Button, Context, Event, Key, RichText, Stroke, Ui, vec2};
use evdev::KeyCode;

use super::theme::{self, AMBER, BACKGROUND, BORDER, MINT, MUTED, TEXT};
use crate::config::Config;
use crate::keys::{key_code, key_label};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Cast,
    Interact,
    Lure,
    Rod,
}

impl Action {
    fn label(self) -> &'static str {
        match self {
            Self::Cast => "Cast",
            Self::Interact => "Interact",
            Self::Lure => "Lure",
            Self::Rod => "Fishing rod",
        }
    }

    fn binding(self, config: &mut Config) -> &mut KeyCode {
        match self {
            Self::Cast => &mut config.cast_key,
            Self::Interact => &mut config.interact_key,
            Self::Lure => &mut config.lure_key,
            Self::Rod => &mut config.fishing_rod_key,
        }
    }
}

#[derive(Default)]
pub(super) struct Bindings {
    armed: Option<Action>,
    rejected: bool,
}

impl Bindings {
    pub(super) fn capturing(&self) -> bool {
        self.armed.is_some()
    }

    pub(super) fn cancel(&mut self) {
        self.armed = None;
        self.rejected = false;
    }

    pub(super) fn capture(&mut self, ctx: &Context, config: &mut Config) {
        if self.armed.is_none() {
            return;
        }
        ctx.input_mut(|input| {
            if !input.focused || input.pointer.any_pressed() {
                self.cancel();
                return;
            }
            input.events.retain(|event| {
                self.handle(event, config);
                !matches!(
                    event,
                    Event::Key { .. } | Event::Text(_) | Event::Paste(_) | Event::Copy | Event::Cut
                )
            });
        });
    }

    fn handle(&mut self, event: &Event, config: &mut Config) {
        let Some(action) = self.armed else { return };
        let Event::Key {
            key,
            physical_key,
            pressed: true,
            repeat: false,
            modifiers,
        } = *event
        else {
            return;
        };
        if key == Key::Escape {
            self.cancel();
            return;
        }
        let Some(code) = physical_key
            .and_then(key_code)
            .filter(|_| modifiers.is_none())
        else {
            self.rejected = true;
            return;
        };
        *action.binding(config) = code;
        self.cancel();
    }

    pub(super) fn show(&mut self, ui: &mut Ui, config: &mut Config) {
        ui.columns(2, |columns| {
            for (column, actions) in columns.iter_mut().zip([
                [Action::Cast, Action::Lure],
                [Action::Interact, Action::Rod],
            ]) {
                for action in actions {
                    let armed = self.armed == Some(action);
                    let text = if armed {
                        "Press key…"
                    } else {
                        key_label(*action.binding(config))
                    };
                    column.horizontal(|ui| {
                        ui.label(action.label());
                        theme::right(ui, |ui| {
                            let color = if armed { MINT } else { TEXT };
                            let button = Button::new(RichText::new(text).monospace().color(color))
                                .stroke(Stroke::new(1.0, if armed { MINT } else { BORDER }))
                                .fill(BACKGROUND)
                                .min_size(vec2(99.0, 31.0));
                            let response = ui.add(button);
                            response.widget_info(|| {
                                egui::WidgetInfo::labeled(
                                    egui::WidgetType::Button,
                                    ui.is_enabled(),
                                    format!("{}: {text}", action.label()),
                                )
                            });
                            if response.clicked() {
                                response.surrender_focus();
                                self.armed = Some(action);
                                self.rejected = false;
                            }
                        });
                    });
                }
            }
        });
        let (hint, color) = if self.rejected {
            (
                "Unsupported binding. Use one key without modifiers, or Esc to cancel.",
                AMBER,
            )
        } else if self.capturing() {
            (
                "Press a letter, digit, F1–F12 or punctuation key. Esc cancels.",
                MINT,
            )
        } else {
            (
                "Click a binding, then press the key you use in the game.",
                MUTED,
            )
        };
        ui.label(RichText::new(hint).small().color(color));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(key: Key, physical_key: Key, modifiers: egui::Modifiers) -> Event {
        Event::Key {
            key,
            physical_key: Some(physical_key),
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    #[test]
    fn only_the_first_physical_key_changes_a_binding() {
        let mut bindings = Bindings {
            armed: Some(Action::Interact),
            ..Bindings::default()
        };
        let mut config = Config::default();
        bindings.handle(&press(Key::Z, Key::Y, egui::Modifiers::NONE), &mut config);
        bindings.handle(&press(Key::F5, Key::F5, egui::Modifiers::NONE), &mut config);
        assert_eq!(config.interact_key, KeyCode::KEY_Y);
        assert!(!bindings.capturing());
    }

    #[test]
    fn modifiers_and_unsupported_keys_do_not_change_a_binding_and_escape_cancels() {
        let mut bindings = Bindings {
            armed: Some(Action::Rod),
            ..Bindings::default()
        };
        let mut config = Config::default();
        let original = config.clone();
        for event in [
            Event::Key {
                key: Key::Backslash,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            },
            press(Key::F8, Key::F8, egui::Modifiers::CTRL),
            press(Key::Space, Key::Space, egui::Modifiers::NONE),
        ] {
            bindings.handle(&event, &mut config);
            assert!(bindings.capturing());
            assert_eq!(config, original);
        }
        bindings.handle(
            &press(Key::Escape, Key::Escape, egui::Modifiers::NONE),
            &mut config,
        );
        assert!(!bindings.capturing());
        assert_eq!(config, original);
    }
}
