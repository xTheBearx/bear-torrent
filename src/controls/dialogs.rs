//! Modal dialogs, action buttons and default activation.

use super::width_of;
use crate::theme::{DIALOG_MARGIN, GAP};
use eframe::egui::{self, Color32, Frame, Key, Ui};

/// The buttons of a dialog, at the right. Returns the one that was clicked.
pub fn dialog_buttons(ui: &mut Ui, buttons: &[(&str, bool)]) -> Option<usize> {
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
            if ui.add_enabled(*enabled, egui::Button::new(*text)).clicked() {
                clicked = Some(i);
            }
        }
    });
    clicked
}

/// A question or a set of choices over the window. Returns false when Esc or a
/// click beside it closes it.
pub fn dialog(
    ctx: &egui::Context,
    id: &str,
    width: f32,
    add: impl FnOnce(&mut Ui),
) -> bool {
    let style = ctx.global_style();
    let frame = Frame::new()
        .fill(style.visuals.panel_fill)
        .stroke(style.visuals.window_stroke)
        .inner_margin(DIALOG_MARGIN);
    let modal = egui::Modal::new(egui::Id::unique(id))
        .frame(frame)
        .backdrop_color(Color32::from_black_alpha(160));
    let shown = modal.show(ctx, |ui| {
        ui.set_width(width.min(ctx.content_rect().width() - 40.));
        add(ui);
    });
    !shown.should_close()
}

/// Enter was pressed, and no button would take it.
pub fn enter(ui: &Ui, field: Option<egui::Id>) -> bool {
    let focus = ui.memory(|m| m.focused());
    (focus.is_none() || focus == field)
        && ui.input(|i| i.key_pressed(Key::Enter))
}
