//! Shared presentation helpers and controls for every page.

mod bars;
mod buttons;
mod dialogs;
mod display;
mod fields;
mod menus;

pub use bars::{alarm, bar, fact, icon_button, view, Icon};
pub use buttons::{button, main_button, tool, work_button, Work};
pub use dialogs::{dialog, dialog_buttons, dialog_buttons_why, enter, Dismiss};
pub use display::{card, note, progress, table_title, Columns, Tone};
pub use fields::{drop_down, field, options, tick};
pub use menus::{menu, menu_body, menu_command, menu_line, menu_row, side_row};

use crate::theme::{colors, BODY, LINE, MARK_LINE};
use eframe::egui::{
    self, Color32, FontId, Rect, Response, RichText, Stroke, StrokeKind, Ui,
};

fn line(color: Color32) -> Stroke {
    Stroke::new(LINE, color)
}

fn width_of(ui: &Ui, text: &str) -> f32 {
    let font = FontId::proportional(BODY);
    let galley = ui
        .painter()
        .layout_no_wrap(text.into(), font, Color32::WHITE);
    galley.size().x
}

/// Words in the middle of the height, cut short with … when they do not fit.
fn words(ui: &Ui, rect: Rect, text: RichText, color: Color32) {
    let galley = egui::WidgetText::from(text.color(color)).into_galley(
        ui,
        Some(egui::TextWrapMode::Truncate),
        rect.width(),
        egui::TextStyle::Body,
    );
    let y = rect.center().y - galley.size().y / 2.;
    ui.painter()
        .galley(egui::pos2(rect.left(), y), galley, color);
}

/// The line around what has the keyboard.
pub fn focus_line(ui: &Ui, response: &Response) {
    if response.has_focus() {
        let stroke = Stroke::new(MARK_LINE, colors(ui).accent);
        ui.painter()
            .rect_stroke(response.rect, 2., stroke, StrokeKind::Inside);
    }
}

/// A shortcut as the menus and tooltips write it.
pub fn key_text(ctx: &egui::Context, keys: &egui::KeyboardShortcut) -> String {
    ctx.format_shortcut(keys)
        .replace("Comma", ",")
        .replace("Plus", "+")
        .replace("Minus", "−")
}

/// The user moves with the keyboard, so show where it is.
pub fn by_keyboard(ui: &Ui) -> bool {
    let id = egui::Id::unique("by keyboard");
    let before = ui.data(|d| d.get_temp(id)).unwrap_or(false);
    let last = ui.input(|i| {
        i.events.iter().rev().find_map(|e| match e {
            egui::Event::Key { pressed: true, .. } => Some(true),
            egui::Event::PointerButton { pressed: true, .. } => Some(false),
            _ => None,
        })
    });
    let now = last.unwrap_or(before);
    if now != before {
        ui.data_mut(|d| d.insert_temp(id, now));
    }
    now
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_choices_and_actions_preserve_the_current_value() {
        let ctx = egui::Context::default();
        let mut value = 42;
        let mut output = ctx.run_ui(Default::default(), |ui| {
            options(ui, "empty", &mut value, &[]);
            let label = ui.label("Unavailable");
            drop_down(ui, (&label, 100.), &mut value, (&[], i32::to_string));
            assert_eq!(dialog_buttons(ui, &[]), None);
        });
        output.textures_delta.clear();
        assert_eq!(value, 42);
    }
}
