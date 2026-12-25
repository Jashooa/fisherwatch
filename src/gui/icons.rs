use eframe::egui::{self, Color32, Painter, Pos2, Sense, Stroke, Ui, WidgetInfo, WidgetType, vec2};

use super::theme::{BLUE, CONTROL, HOVER, MINT, MUTED, SOFT, TEXT};

pub(super) enum Icon {
    Pin,
    Compact,
    Expand,
}

pub(super) fn button(ui: &mut Ui, icon: Icon, selected: bool, name: &str) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(31.0, 30.0), Sense::click());
    response.widget_info(|| WidgetInfo::selected(WidgetType::Button, true, selected, name));
    let hover = response.hovered() || response.has_focus();
    let color = if selected {
        MINT
    } else if hover {
        TEXT
    } else {
        SOFT
    };
    let painter = ui.painter();
    painter.rect_filled(rect, 6, if hover { HOVER } else { CONTROL });
    let stroke = Stroke::new(1.6, color);
    let point = |x, y| rect.center() + vec2(x, y);
    match icon {
        Icon::Pin => {
            painter.line_segment([point(0.0, 2.0), point(0.0, 8.0)], stroke);
            painter.line_segment([point(-5.0, -7.0), point(5.0, -7.0)], stroke);
            painter.line_segment([point(-6.0, 2.0), point(6.0, 2.0)], stroke);
            for side in [-1.0, 1.0] {
                let neck = point(3.5 * side, -1.0);
                painter.line_segment([point(3.5 * side, -7.0), neck], stroke);
                painter.line_segment([neck, point(6.0 * side, 2.0)], stroke);
            }
        }
        Icon::Compact | Icon::Expand => {
            let (corner, end) = match icon {
                Icon::Compact => (2.0, 7.0),
                _ => (7.0, 2.0),
            };
            for x in [-1.0, 1.0] {
                for y in [-1.0, 1.0] {
                    let joint = point(x * corner, y * corner);
                    painter.line_segment([joint, point(x * corner, y * end)], stroke);
                    painter.line_segment([joint, point(x * end, y * corner)], stroke);
                }
            }
        }
    }
    response.on_hover_text(name).clicked()
}

pub(super) fn logo(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(33.0, 32.0), Sense::hover());
    let painter = ui.painter();
    let point = |x, y| rect.center() + vec2(x, y);
    let nose = point(15.0, -2.0);
    let tail = point(-7.0, -2.0);
    for direction in [-1.0, 1.0] {
        painter.add(egui::epaint::CubicBezierShape::from_points_stroke(
            [
                nose,
                point(9.0, direction * 8.0 - 2.0),
                point(1.0, direction * 8.0 - 2.0),
                tail,
            ],
            false,
            Color32::TRANSPARENT,
            Stroke::new(2.2, MINT),
        ));
        painter.line_segment(
            [tail, point(-14.0, direction * 5.0 - 2.0)],
            Stroke::new(2.2, MINT),
        );
    }
    painter.line_segment(
        [point(-14.0, -7.0), point(-14.0, 3.0)],
        Stroke::new(2.2, MINT),
    );
    painter.circle_filled(point(8.0, -2.5), 1.4, MINT);
    wave(painter, point(1.0, 9.0), BLUE);
}

pub(super) fn wave(painter: &Painter, center: Pos2, color: Color32) {
    for side in [-1.0, 1.0] {
        let p = |x: f32, y: f32| center + vec2(x * side, y * side);
        painter.add(egui::epaint::CubicBezierShape::from_points_stroke(
            [center, p(4.0, -3.0), p(6.0, -3.0), p(10.0, 0.0)],
            false,
            Color32::TRANSPARENT,
            Stroke::new(1.7, color),
        ));
    }
}

pub(super) fn clock(painter: &Painter, center: Pos2, color: Color32) {
    let stroke = Stroke::new(1.6, color);
    painter.circle_stroke(center, 9.0, stroke);
    painter.line_segment([center, center + vec2(0.0, -5.0)], stroke);
    painter.line_segment([center, center + vec2(4.0, 2.0)], stroke);
}

pub(super) fn hook(painter: &Painter, center: Pos2, color: Color32) {
    let p = |x, y| center + vec2(x, y);
    let stroke = Stroke::new(1.7, color);
    painter.circle_stroke(p(5.0, -8.0), 2.0, stroke);
    painter.line_segment([p(5.0, -6.0), p(5.0, 3.0)], stroke);
    painter.add(egui::epaint::CubicBezierShape::from_points_stroke(
        [p(5.0, 3.0), p(5.0, 11.0), p(-7.0, 11.0), p(-7.0, 2.0)],
        false,
        Color32::TRANSPARENT,
        stroke,
    ));
    painter.line_segment([p(-7.0, 2.0), p(-4.0, 4.5)], stroke);
}

pub(super) fn bars(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(18.0, 20.0), Sense::hover());
    for (offset, size) in [(-8.0, 2.0), (-4.0, 5.5), (0.0, 8.5), (4.0, 4.0), (8.0, 2.0)] {
        ui.painter().line_segment(
            [
                rect.center() + vec2(offset, -size),
                rect.center() + vec2(offset, size),
            ],
            Stroke::new(2.0, MUTED),
        );
    }
}
