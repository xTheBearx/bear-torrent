//! Modal dialogs, action buttons and default activation.

use super::{button, focus_line, line, width_of};
use crate::theme::{
    bold, colors, DARK, DIALOG_MARGIN, DIALOG_TITLE, GAP, LIGHT, MARK_LINE,
    VIEW_NAME,
};
use eframe::egui::{
    self, Color32, Frame, Key, Margin, Rect, Role, Sense, Stroke, Ui,
    WidgetInfo,
};

/// The buttons of a dialog, at the right. Returns the one that was clicked.
pub fn dialog_buttons(ui: &mut Ui, buttons: &[(&str, bool)]) -> Option<usize> {
    dialog_buttons_why(ui, buttons, "")
}

/// The same, with a tooltip on a button that cannot be used.
pub fn dialog_buttons_why(
    ui: &mut Ui,
    buttons: &[(&str, bool)],
    why: &str,
) -> Option<usize> {
    if buttons.is_empty() {
        return None;
    }
    let mut clicked = None;
    ui.horizontal(|ui| {
        let gaps = GAP * (buttons.len() - 1) as f32;
        let widths = buttons.iter().map(|(text, _)| width_of(ui, text) + 20.);
        let all = widths.sum::<f32>() + gaps;
        ui.add_space((ui.available_width() - all).max(0.));
        for (i, (text, enabled)) in buttons.iter().enumerate() {
            let shown = button(ui, *enabled, *text);
            if shown.on_disabled_hover_text(why).clicked() {
                clicked = Some(i);
            }
        }
    });
    clicked
}

/// How the user asked for a dialog to go.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Dismiss {
    /// The × or Esc.
    Asked,
    /// A click beside it.
    Beside,
}

/// A popup window: an outline, a title bar with a ×, and what is in it.
pub fn dialog(
    ctx: &egui::Context,
    title: &str,
    width: f32,
    add: impl FnOnce(&mut Ui),
) -> Option<Dismiss> {
    let modal = modal(ctx, title);
    let mut crossed = false;
    let shown = modal.show(ctx, |ui| {
        ui.set_width(width.min(ctx.content_rect().width() - 40.));
        let gap = ui.spacing().item_spacing;
        ui.spacing_mut().item_spacing.y = 0.;
        crossed = title_bar(ui, title);
        let inner = Frame::new().inner_margin(Margin::same(DIALOG_MARGIN));
        inner.show(ui, |ui| {
            ui.spacing_mut().item_spacing = gap;
            ui.set_width(ui.available_width());
            add(ui);
        });
    });
    if crossed {
        return Some(Dismiss::Asked);
    }
    if shown.backdrop_response.clicked() {
        return Some(Dismiss::Beside);
    }
    shown.should_close().then_some(Dismiss::Asked)
}

/// The frame with its accent outline, over a darkened window.
fn modal(ctx: &egui::Context, title: &str) -> egui::Modal {
    let visuals = ctx.global_style().visuals.clone();
    let palette = if visuals.dark_mode { &DARK } else { &LIGHT };
    let frame = Frame::new()
        .fill(visuals.window_fill)
        .stroke(Stroke::new(MARK_LINE, palette.accent));
    egui::Modal::new(egui::Id::unique(("dialog", title)))
        .frame(frame)
        .backdrop_color(Color32::from_black_alpha(160))
}

/// The title, and the × that does what Esc does. Returns true when clicked.
fn title_bar(ui: &mut Ui, title: &str) -> bool {
    let p = colors(ui);
    let size = egui::vec2(ui.available_width(), DIALOG_TITLE);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect_filled(rect, 0., p.button);
    let under = Stroke::new(MARK_LINE, p.accent);
    ui.painter()
        .hline(rect.x_range(), rect.bottom() - 1., under);
    let text = egui::WidgetText::from(bold(title, VIEW_NAME).color(p.text))
        .into_galley(
            ui,
            Some(egui::TextWrapMode::Truncate),
            rect.width() - DIALOG_TITLE - 2. * f32::from(DIALOG_MARGIN),
            egui::TextStyle::Body,
        );
    let at = egui::pos2(
        rect.left() + f32::from(DIALOG_MARGIN),
        rect.center().y - text.size().y / 2.,
    );
    ui.painter().galley(at, text, p.text);
    cross(ui, rect)
}

fn cross(ui: &mut Ui, bar: Rect) -> bool {
    let p = colors(ui);
    let middle = egui::pos2(bar.right() - DIALOG_TITLE / 2., bar.center().y);
    let area = Rect::from_center_size(middle, egui::vec2(24., 24.));
    let id = ui.scope_id().with("close");
    let response = ui.interact(area, id, Sense::click());
    let color = if response.hovered() { p.text } else { p.muted };
    for [x, y] in [[-4., -4.], [-4., 4.]] {
        let arm = egui::vec2(x, y);
        ui.painter()
            .line_segment([middle + arm, middle - arm], line(color));
    }
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Close"));
    focus_line(ui, &response);
    response.on_hover_text("Close (Esc)").clicked()
}

/// Enter was pressed, and no button would take it.
pub fn enter(ui: &Ui, field: Option<egui::Id>) -> bool {
    let focus = ui.memory(|m| m.focused());
    (focus.is_none() || focus == field)
        && ui.input(|i| i.key_pressed(Key::Enter))
}
