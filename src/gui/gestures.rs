use eframe::egui::{
    self, Context, Event, Modifiers, PointerButton, Pos2, RawInput, Rect, Ui, pos2, vec2,
};

use super::header::SessionAction;
use super::meter;

fn frame(ctx: &Context, events: Vec<Event>, mut draw: impl FnMut(&mut Ui)) {
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(500.0, 120.0))),
        events,
        ..RawInput::default()
    };
    let _ = ctx.run(input, |ctx| {
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ctx, |ui| draw(ui));
    });
}

fn button(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    }
}

#[test]
fn releasing_stop_after_a_disconnect_cannot_start_fishing() {
    let ctx = Context::default();
    let draw = |action: SessionAction, events| {
        let mut clicked = false;
        frame(&ctx, events, |ui| {
            clicked |= action.button(ui, false, true).clicked()
        });
        clicked
    };
    let pos = pos2(30.0, 15.0);
    draw(SessionAction::Stop, vec![Event::PointerMoved(pos)]);
    draw(SessionAction::Stop, vec![button(pos, true)]);
    draw(SessionAction::StartFishing, vec![]);
    assert!(!draw(SessionAction::StartFishing, vec![button(pos, false)]));

    draw(SessionAction::StartFishing, vec![button(pos, true)]);
    assert!(draw(SessionAction::StartFishing, vec![button(pos, false)]));
}

#[test]
fn a_threshold_drag_uses_the_release_position_even_on_a_coalesced_frame() {
    let ctx = Context::default();
    let mut threshold = -24.0;
    let mut update = |events| {
        frame(&ctx, events, |ui| {
            meter::scale(ui, None, &mut threshold, true, false)
        });
        threshold
    };
    let start = pos2(300.0, 12.0);
    let end = pos2(100.0, 12.0);
    update(vec![Event::PointerMoved(start)]);
    update(vec![button(start, true)]);
    assert_eq!(update(vec![Event::PointerMoved(pos2(250.0, 12.0))]), -30.0);
    assert_eq!(
        update(vec![Event::PointerMoved(end), button(end, false)]),
        -48.0
    );
}
