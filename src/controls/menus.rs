//! Menu containers, command rows and separators.

use super::{line, width_of, words, Columns};
use crate::theme::{colors, MARK_LINE, MENU_ROW};
use eframe::egui::{self, Rect, Role, Sense, Ui, WidgetInfo};

fn palette(
    ui: &Ui,
    rect: Rect,
    enabled: bool,
    here: bool,
) -> (egui::Color32, egui::Color32) {
    let p = colors(ui);
    if here {
        ui.painter().rect_filled(rect, 0., p.selection);
        (p.on_selection, p.on_selection)
    } else if enabled {
        (p.text, p.muted)
    } else {
        (p.disabled, p.disabled)
    }
}

fn paint_row(
    ui: &Ui,
    rect: Rect,
    [text, keys]: [&str; 2],
    (color, weak): (egui::Color32, egui::Color32),
) {
    let end = rect.right() - 8.;
    let keys_at = end - width_of(ui, keys);
    let inner = rect.with_min_x(rect.left() + 24.);
    words(ui, inner.with_max_x(keys_at - 4.), text.into(), color);
    words(
        ui,
        Rect::from_x_y_ranges(keys_at - 1.0..=end + 2., rect.y_range()),
        keys.into(),
        weak,
    );
}

fn check_mark(ui: &Ui, rect: Rect, color: egui::Color32) {
    let mark = Rect::from_min_size(
        rect.min + egui::vec2(6., 0.),
        egui::vec2(18., MENU_ROW),
    );
    words(ui, mark, "✓".into(), color);
}

fn row(
    ui: &mut Ui,
    enabled: bool,
    on: bool,
    [text, keys]: [&str; 2],
) -> egui::Response {
    let size = egui::vec2(ui.available_width(), MENU_ROW);
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(size, sense);
    let here = enabled && (response.hovered() || response.has_focus());
    let colors = palette(ui, rect, enabled, here);
    if on {
        check_mark(ui, rect, colors.0);
    }
    paint_row(ui, rect, [text, keys], colors);
    response.widget_info(|| {
        WidgetInfo::selected(Role::MenuItem, enabled, on, text)
    });
    if enabled && response.clicked() {
        ui.close();
    }
    response
}

/// One choice in a list. Returns true, and closes the menu, when it is chosen.
pub fn menu_row(ui: &mut Ui, on: bool, words: [&str; 2]) -> bool {
    row(ui, true, on, words).clicked()
}

/// One command in a menu. When it cannot be used its tooltip says why.
pub fn menu_command(
    ui: &mut Ui,
    can: Result<(), &str>,
    on: bool,
    words: [&str; 2],
) -> bool {
    let response = row(ui, can.is_ok(), on, words);
    match can {
        Ok(()) => response.clicked(),
        Err(why) => {
            response.on_hover_text(why);
            false
        }
    }
}

pub fn menu_line(ui: &mut Ui) {
    let size = egui::vec2(ui.available_width(), 7.);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let x = rect.left() + 6.0..=rect.right() - 6.;
    ui.painter()
        .hline(x, rect.center().y, line(colors(ui).border));
}

/// Set up the inside of a menu.
pub fn menu_body(ui: &mut Ui, width: f32) {
    ui.spacing_mut().item_spacing.y = 0.;
    ui.set_width(width);
}

/// A menu in the bar at the top.
pub fn menu(ui: &mut Ui, name: &str, add: impl FnOnce(&mut Ui)) {
    ui.menu_button(name, |ui| {
        menu_body(ui, 250.);
        add(ui);
    });
}

/// One row of a list at a side, such as the pages of the settings. Returns
/// true when it is chosen.
pub fn side_row(ui: &mut Ui, current: bool, name: &str) -> bool {
    let p = colors(ui);
    let size = egui::vec2(ui.available_width(), MENU_ROW);
    let (rect, row) = ui.allocate_exact_size(size, Sense::click());
    let color = if current { p.on_selection } else { p.text };
    if current {
        ui.painter().rect_filled(rect, 0., p.selection);
    } else if row.hovered() {
        ui.painter().rect_filled(rect, 0., p.hover);
    }
    Columns::new(rect, &[]).text(ui, 0, name.into(), color);
    row.widget_info(|| WidgetInfo::selected(Role::Tab, true, current, name));
    if row.has_focus() {
        let line = egui::Stroke::new(MARK_LINE, p.accent);
        let inside = egui::StrokeKind::Inside;
        ui.painter().rect_stroke(rect, 0., line, inside);
    }
    row.clicked()
}
