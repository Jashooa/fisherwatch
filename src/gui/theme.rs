use eframe::egui::{
    self, Color32, Context, FontId, Frame, Margin, RichText, Stroke, TextStyle, Ui, vec2,
};

pub(super) const BACKGROUND: Color32 = Color32::from_rgb(14, 20, 29);
pub(super) const PANEL: Color32 = Color32::from_rgb(22, 31, 43);
pub(super) const BORDER: Color32 = Color32::from_rgb(43, 57, 73);
pub(super) const CONTROL: Color32 = Color32::from_rgb(31, 44, 59);
pub(super) const HOVER: Color32 = Color32::from_rgb(43, 61, 79);
pub(super) const TEXT: Color32 = Color32::from_rgb(232, 240, 249);
pub(super) const SOFT: Color32 = Color32::from_rgb(186, 202, 218);
pub(super) const MUTED: Color32 = Color32::from_rgb(147, 166, 186);
pub(super) const MINT: Color32 = Color32::from_rgb(74, 222, 190);
pub(super) const BLUE: Color32 = Color32::from_rgb(114, 180, 255);
pub(super) const AMBER: Color32 = Color32::from_rgb(255, 196, 109);
pub(super) const CORAL: Color32 = Color32::from_rgb(255, 133, 143);
pub(super) const GAP: f32 = 12.0;
pub(super) const INSET: i8 = 18;

pub(super) fn install(ctx: &Context) {
    ctx.set_theme(egui::Theme::Dark);
    ctx.style_mut(|style| {
        let visuals = &mut style.visuals;
        visuals.panel_fill = BACKGROUND;
        visuals.window_fill = PANEL;
        visuals.extreme_bg_color = BACKGROUND;
        visuals.faint_bg_color = CONTROL;
        visuals.error_fg_color = CORAL;
        visuals.warn_fg_color = AMBER;
        visuals.selection.bg_fill = Color32::from_rgb(21, 82, 83);
        visuals.selection.stroke = Stroke::new(1.5, MINT);
        visuals.interact_cursor = Some(egui::CursorIcon::PointingHand);
        let widgets = &mut visuals.widgets;
        for (widget, background, foreground) in [
            (&mut widgets.noninteractive, PANEL, SOFT),
            (&mut widgets.inactive, CONTROL, TEXT),
            (&mut widgets.hovered, HOVER, TEXT),
            (&mut widgets.open, HOVER, MINT),
            (&mut widgets.active, BORDER, MINT),
        ] {
            widget.bg_fill = background;
            widget.weak_bg_fill = background;
            widget.bg_stroke = Stroke::new(1.0, BORDER);
            widget.fg_stroke = Stroke::new(1.5, foreground);
            widget.corner_radius = 6.into();
            widget.expansion = 0.0;
        }
        widgets.hovered.bg_stroke = Stroke::new(1.0, MUTED);
        widgets.active.bg_stroke = Stroke::new(1.0, MINT);
        style.spacing.item_spacing = vec2(9.0, 8.0);
        style.spacing.button_padding = vec2(11.0, 6.0);
        style.spacing.interact_size = vec2(42.0, 28.0);
        style.spacing.icon_width = 16.0;
        style
            .text_styles
            .insert(TextStyle::Body, FontId::proportional(15.0));
        style
            .text_styles
            .insert(TextStyle::Button, FontId::proportional(14.0));
        style
            .text_styles
            .insert(TextStyle::Monospace, FontId::monospace(13.0));
        style
            .text_styles
            .insert(TextStyle::Small, FontId::proportional(13.0));
    });
}

pub(super) fn card() -> Frame {
    Frame::new()
        .fill(PANEL)
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(12)
        .inner_margin(Margin::symmetric(16, 12))
}

pub(super) fn title(label: &str) -> RichText {
    RichText::new(label).size(17.0).color(TEXT).strong()
}

pub(super) fn right(ui: &mut Ui, content: impl FnOnce(&mut Ui)) {
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), content);
}

pub(super) fn dot(ui: &mut Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(8.0, 8.0), egui::Sense::hover());
    ui.painter().circle_filled(rect.center(), 3.5, color);
}
