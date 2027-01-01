//! The column titles, their widths, and the button that removes a row.

use super::{super::Direction, Table, COLUMNS};
use crate::{
    controls::{focus_line, table_title},
    theme::{colors, BODY, LINE},
};
use eframe::egui::{
    self, Color32, EventFilter, Key, Rect, Role, Sense, Stroke, Ui, WidgetInfo,
};

/// How far an arrow key moves the edge of a column.
const STEP: f32 = 10.;

fn heading(ui: &mut Ui, cell: Rect, id: egui::Id, text: &str) -> bool {
    let title = ui.interact(cell, id, Sense::click());
    table_title(ui, cell, text);
    title.widget_info(|| WidgetInfo::labeled(Role::Button, true, text));
    focus_line(ui, &title);
    title.clicked()
}

/// How far the arrows move the edge that has the keyboard.
fn arrows(ui: &Ui, edge: &egui::Response) -> f32 {
    if !edge.has_focus() {
        return 0.;
    }
    let filter = EventFilter {
        horizontal_arrows: true,
        ..Default::default()
    };
    ui.memory_mut(|m| m.set_focus_lock_filter(edge.id, filter));
    ui.input(|i| {
        let right = i.num_presses(Key::ArrowRight) as f32;
        (right - i.num_presses(Key::ArrowLeft) as f32) * STEP
    })
}

impl Table {
    pub(super) fn header(
        &mut self,
        ui: &mut Ui,
        cells: &[Rect],
        shown: &[usize],
    ) {
        for (place, column) in shown.iter().enumerate() {
            let (kind, name) = COLUMNS[*column];
            let sorted = self.sort.filter(|(c, _)| *c == kind);
            let text = match sorted {
                None => name.into(),
                Some((_, Direction::Ascending)) => format!("{name} ▴"),
                Some((_, Direction::Descending)) => format!("{name} ▾"),
            };
            let id = ui.scope_id().with(("title", column));
            if heading(ui, cells[place], id, &text) {
                self.cycle_sort(kind);
            }
            if place > 0 {
                self.resize(ui, cells[place], *column);
            }
        }
    }

    fn resize(&mut self, ui: &mut Ui, cell: Rect, column: usize) {
        let p = colors(ui);
        let line = Stroke::new(LINE, p.border);
        ui.painter().vline(cell.left(), cell.y_range(), line);
        let x = cell.left() - 3.0..=cell.left() + 3.;
        let edge = Rect::from_x_y_ranges(x, cell.y_range());
        let id = ui.scope_id().with(("edge", column));
        let edge = ui.interact(edge, id, Sense::click_and_drag());
        let moved = edge.drag_delta().x + arrows(ui, &edge);
        if moved != 0. {
            // The edge is the left one, so the column shrinks to the right.
            let width = &mut self.widths[column - 1];
            *width = (*width - moved).clamp(50., 300.);
        }
        let name = format!("Width of the {} column", COLUMNS[column].1);
        edge.widget_info(|| WidgetInfo::labeled(Role::Slider, true, &name));
        focus_line(ui, &edge);
        edge.on_hover_and_drag_cursor(egui::CursorIcon::ResizeHorizontal);
    }
}

pub(super) fn remove_button(
    ui: &mut Ui,
    (id, name): (u64, &str),
    rect: Rect,
    color: Color32,
) -> bool {
    let p = colors(ui);
    let id = ui.scope_id().with(("remove", id));
    let close = ui.interact(rect, id, Sense::click());
    if close.hovered() {
        let line = Stroke::new(LINE, p.button_border);
        let inside = egui::StrokeKind::Inside;
        ui.painter().rect(close.rect, 2., p.button, line, inside);
    }
    let color = if close.hovered() { p.text } else { color };
    let font = egui::FontId::proportional(BODY);
    let middle = egui::Align2::CENTER_CENTER;
    ui.painter()
        .text(close.rect.center(), middle, "✕", font, color);
    focus_line(ui, &close);
    close.widget_info(|| {
        let text = format!("Remove {name} from the list");
        WidgetInfo::labeled(Role::Button, true, text)
    });
    close
        .on_hover_text("Take it off the list. The files are kept. (Delete)")
        .clicked()
}
