//! Readouts, progress bars and compact tables.

use super::{line, width_of, words};
use crate::theme::{
    bold, colors, BODY, CARD_EDGE, CARD_HEIGHT, FIGURE, GAP_GROUP, LIST_ROW,
    SMALL,
};
use eframe::egui::{
    self, Color32, FontId, Rect, RichText, Role, Sense, StrokeKind, Ui,
    WidgetInfo,
};

/// The title of a group: small spaced capitals.
pub fn heading(ui: &mut Ui, text: &str) {
    let text = RichText::new(text.to_uppercase()).size(SMALL);
    ui.label(text.extra_letter_spacing(1.).color(colors(ui).muted));
}

#[derive(Clone, Copy, PartialEq)]
pub enum Tone {
    Warning,
    Danger,
}

/// Something that needs attention, and at the right what puts it right.
pub fn note(ui: &mut Ui, tone: Tone, text: &str, button: Option<&str>) -> bool {
    let p = colors(ui);
    let (fill, edge, color, sign) = match tone {
        Tone::Warning => (p.chosen_bg, p.chosen, p.on_chosen, "⚠"),
        Tone::Danger => (p.panel, p.fail, p.fail, "✕"),
    };
    let all = ui.available_width();
    let wide = button.map_or(0., |b| width_of(ui, b) + 20.);
    let gap = if button.is_some() { GAP_GROUP } else { 0. };
    let words = egui::WidgetText::from(RichText::new(text).color(color))
        .into_galley(
            ui,
            Some(egui::TextWrapMode::Wrap),
            (all - 20. - 18. - gap - wide).max(80.),
            egui::TextStyle::Body,
        );
    let inside =
        words
            .size()
            .y
            .max(if button.is_some() { LIST_ROW } else { 0. });
    let size = egui::vec2(all, inside + 14.);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(Role::Label, true, text));
    let edge = line(edge);
    ui.painter().rect(rect, 0., fill, edge, StrokeKind::Inside);
    let top = rect.center().y - words.size().y / 2.;
    let left = rect.left() + 10.;
    let font = FontId::proportional(BODY);
    let start = egui::Align2::LEFT_TOP;
    ui.painter()
        .text(egui::pos2(left, top), start, sign, font, color);
    ui.painter()
        .galley(egui::pos2(left + 18., top), words, color);
    button.is_some_and(|button| {
        let at = egui::pos2(
            rect.right() - 10. - wide,
            rect.center().y - LIST_ROW / 2.,
        );
        let place = Rect::from_min_size(at, egui::vec2(wide, LIST_ROW));
        // `ui.put` would move what follows up beside the button.
        let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(place));
        inside.button(button).clicked()
    })
}

/// One figure at a glance, with the color of its state at the left edge.
pub fn card(
    ui: &mut Ui,
    width: f32,
    color: Color32,
    title: &str,
    figure: &str,
    detail: &str,
) {
    let p = colors(ui);
    let size = egui::vec2(width, CARD_HEIGHT);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter();
    painter.rect(rect, 4., p.panel, line(p.border), StrokeKind::Inside);
    let edge = rect.with_max_x(rect.left() + CARD_EDGE);
    let round = egui::CornerRadius {
        nw: 4,
        sw: 4,
        ..Default::default()
    };
    painter.rect_filled(edge, round, color);
    let inner = rect.shrink2(egui::vec2(14., 6.));
    let row = |top: f32, height: f32| {
        let top = inner.top() + top;
        Rect::from_x_y_ranges(inner.x_range(), top..=top + height)
    };
    let title_text = RichText::new(title.to_uppercase()).size(SMALL);
    words(
        ui,
        row(0., 15.),
        title_text.extra_letter_spacing(1.),
        p.muted,
    );
    words(ui, row(15., 25.), bold(figure, FIGURE), color);
    words(ui, row(41., 16.), detail.into(), p.text);
    response.widget_info(|| {
        let text = format!("{title}: {figure}, {detail}");
        WidgetInfo::labeled(Role::Label, true, text)
    });
}

/// How far something is, as a bar in `rect`.
pub fn progress(ui: &Ui, rect: Rect, part: f32, fill: Color32) {
    let p = colors(ui);
    let part = if part.is_finite() {
        part.clamp(0., 1.)
    } else {
        0.
    };
    ui.painter().rect_filled(rect, 2., p.border);
    let done = rect.with_max_x(rect.left() + rect.width() * part);
    ui.painter().rect_filled(done, 2., fill);
}

/// The columns of a table: the first takes what the others leave.
pub struct Columns(pub Vec<Rect>);

impl Columns {
    pub fn new(row: Rect, widths: &[f32]) -> Self {
        let mut right = row.right();
        let mut all = Vec::new();
        for width in widths.iter().rev() {
            all.push(Rect::from_x_y_ranges(
                right - width..=right,
                row.y_range(),
            ));
            right -= width;
        }
        all.push(row.with_max_x(right));
        all.reverse();
        Self(all)
    }

    pub fn text(&self, ui: &Ui, column: usize, text: RichText, color: Color32) {
        words(ui, self.0[column].shrink2(egui::vec2(8., 0.)), text, color);
    }
}

pub fn table_title(ui: &Ui, rect: Rect, text: &str) {
    let title = RichText::new(text).size(SMALL).extra_letter_spacing(1.);
    let inner = rect.shrink2(egui::vec2(8., 0.));
    words(ui, inner, title, colors(ui).muted);
}
