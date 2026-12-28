//! Small controls that egui does not have.

use super::theme::{palette, strong};
use eframe::egui::{
    self, Align2, Color32, FontId, Label, Response, RichText, Sense, Stroke, StrokeKind, Ui,
    WidgetInfo, WidgetType, pos2, vec2,
};

pub fn short(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.into(),
    }
}

/// Text cut to a width; all of it on hover.
pub fn cell(ui: &mut Ui, width: f32, text: &str, color: Color32) {
    let size = vec2(width, ui.spacing().interact_size.y);
    let layout = egui::Layout::left_to_right(egui::Align::Center);
    ui.allocate_ui_with_layout(size, layout, |ui| {
        ui.set_min_width(width);
        ui.add(Label::new(RichText::new(text).color(color)).truncate());
    });
}

pub fn dot(ui: &mut Ui, color: Color32, size: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    ui.painter().circle_filled(rect.center(), size / 2.0, color);
}

/// A button whose name for screen readers says what it is for.
pub fn button_for(ui: &mut Ui, label: &str, what: &str) -> Response {
    let button = ui.button(label);
    button
        .widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, format!("{label}: {what}")));
    button
}

fn focus_ring(ui: &Ui, response: &Response, radius: f32) {
    if response.has_focus() {
        let ring = ui.visuals().selection.stroke;
        ui.painter()
            .rect_stroke(response.rect, radius, ring, StrokeKind::Inside);
    }
}

pub fn nav_item(
    ui: &mut Ui,
    title: &str,
    detail: Option<&str>,
    color: Option<Color32>,
    selected: bool,
) -> Response {
    let p = palette(ui);
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 50.0), Sense::click());
    response
        .widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, true, selected, title));
    if selected || response.hovered() {
        ui.painter()
            .rect_filled(rect, 8.0, if selected { p.line } else { p.hover });
    }
    let left = rect.left() + if color.is_some() { 30.0 } else { 12.0 };
    if let Some(color) = color {
        ui.painter()
            .circle_filled(pos2(rect.left() + 16.0, rect.top() + 17.0), 5.0, color);
    }
    let clip = ui.painter().with_clip_rect(rect.shrink2(vec2(8.0, 0.0)));
    clip.text(
        pos2(left, rect.top() + 17.0),
        Align2::LEFT_CENTER,
        title,
        FontId::new(14.0, strong()),
        p.text,
    );
    if let Some(detail) = detail {
        clip.text(
            pos2(left, rect.top() + 35.0),
            Align2::LEFT_CENTER,
            detail,
            FontId::proportional(12.5),
            p.quiet,
        );
    }
    focus_ring(ui, &response, 8.0);
    response
}

pub fn switch(ui: &mut Ui, on: bool, label: &str) -> Response {
    let p = palette(ui);
    let (rect, response) = ui.allocate_exact_size(vec2(44.0, 28.0), Sense::click());
    response.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, true, on, label));
    let track = egui::Rect::from_center_size(rect.center() - vec2(4.0, 0.0), vec2(34.0, 19.0));
    let t = ui.ctx().animate_bool_responsive(response.id, on);
    let (fill, line) = match (on, response.hovered()) {
        (true, _) => (p.text, p.text),
        (false, true) => (p.hover, p.text),
        (false, false) => (p.control, p.quiet),
    };
    ui.painter()
        .rect(track, 9.5, fill, Stroke::new(1.0, line), StrokeKind::Inside);
    let x = egui::lerp(track.left() + 9.5..=track.right() - 9.5, t);
    ui.painter().circle_filled(
        pos2(x, track.center().y),
        6.0,
        if on { p.page } else { p.quiet },
    );
    focus_ring(ui, &response, 6.0);
    response
}

/// The line of a group, with a triangle that opens and closes it.
pub fn disclosure(ui: &mut Ui, title: &str, open: bool) -> Response {
    let p = palette(ui);
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::click());
    response.widget_info(|| WidgetInfo::selected(WidgetType::CollapsingHeader, true, open, title));
    let c = pos2(rect.left() + 7.0, rect.center().y);
    let shape = match open {
        true => [vec2(-4.0, -2.0), vec2(0.0, 2.5), vec2(4.0, -2.0)],
        false => [vec2(-2.0, -4.0), vec2(2.5, 0.0), vec2(-2.0, 4.0)],
    };
    let color = if response.hovered() { p.text } else { p.quiet };
    ui.painter()
        .line(shape.map(|v| c + v).to_vec(), Stroke::new(1.5, color));
    let font = FontId::new(14.0, strong());
    ui.painter().text(
        pos2(rect.left() + 22.0, c.y),
        Align2::LEFT_CENTER,
        title,
        font,
        p.text,
    );
    focus_ring(ui, &response, 6.0);
    response
}

pub fn meter(ui: &mut Ui, label: &str, percent: f64, note: &str, color: Color32) {
    let p = palette(ui);
    ui.horizontal(|ui| {
        cell(ui, 60.0, label, p.text);
        let (rect, bar) = ui.allocate_exact_size(vec2(260.0, 8.0), Sense::hover());
        bar.widget_info(|| {
            WidgetInfo::labeled(
                WidgetType::ProgressIndicator,
                true,
                format!("{label}: {percent:.0}%, {note}"),
            )
        });
        ui.painter().rect_filled(rect, 4.0, p.line);
        let mut used = rect;
        used.set_width(rect.width() * (percent / 100.0).clamp(0.0, 1.0) as f32);
        ui.painter().rect_filled(used, 4.0, color);
        ui.add_space(4.0);
        cell(ui, 40.0, &format!("{percent:.0}%"), p.text);
        ui.label(RichText::new(note).color(p.quiet));
    });
}
