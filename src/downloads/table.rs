//! Download table layout, painting and input handling.

use super::{
    presentation::{part, percent, row_speed, state, state_color},
    title, Ask, Column, Offers, Table,
};
use crate::{
    controls::{by_keyboard, menu_body, menu_command, Columns},
    list::Item,
    theme::{colors, DOWNLOAD_ROW, LINE, MARK_LINE, SCROLL_BAR, TABLE_HEADER},
    transfer::Progress,
    widgets::{shorten, size},
};
use eframe::egui::{self, Color32, Key, Rect, RichText, Sense, Stroke, Ui};

mod header;

use header::remove_button;

const COLUMNS: [(Column, &str); 5] = [
    (Column::Name, "Name"),
    (Column::Size, "Size"),
    (Column::Done, "Done"),
    (Column::State, "State"),
    (Column::Speed, "Speed"),
];
const REMOVE: f32 = 26.;

/// Header and rows must agree on which columns fit and where they start.
struct Layout {
    shown: Vec<usize>,
    widths: Vec<f32>,
}

impl Layout {
    fn new(width: f32, preferred: &[f32; 4]) -> Self {
        // Make room for the name by removing less important columns first.
        let mut shown = vec![0, 1, 2, 3, 4];
        for drop in [4, 1] {
            let used: f32 = shown[1..].iter().map(|c| preferred[c - 1]).sum();
            if width - used - REMOVE < 150. {
                shown.retain(|c| *c != drop);
            }
        }
        let mut widths: Vec<_> =
            shown[1..].iter().map(|c| preferred[c - 1]).collect();
        // Resizing the window after widening Done and State can still crowd
        // out the name. Fit these cells without changing the user's settings.
        let used: f32 = widths.iter().sum();
        let available = (width - REMOVE - 90.).max(0.);
        if used > available {
            for cell in &mut widths {
                *cell *= available / used;
            }
        }
        widths.push(REMOVE);
        Self { shown, widths }
    }

    fn paint_cells(
        &self,
        ui: &Ui,
        columns: &Columns,
        progress: &Progress,
        (selected, over): (bool, bool),
    ) {
        let p = colors(ui);
        for (place, column) in self.shown.iter().enumerate() {
            let cell = columns.0[place];
            let kind = COLUMNS[*column].0;
            if kind == Column::Done {
                paint_done(ui, cell, progress, selected);
                continue;
            }
            let (text, color) = words_of(ui, kind, cell, (progress, over));
            let color = if selected { p.on_selection } else { color };
            columns.text(ui, place, cell_text(place, text), color);
        }
    }
}

/// What a column says in words, and in which color.
fn words_of(
    ui: &Ui,
    kind: Column,
    cell: Rect,
    (progress, over): (&Progress, bool),
) -> (String, Color32) {
    let p = colors(ui);
    // Muted and colored words are hard to read on the hover color.
    let quiet = |color| if over { p.text } else { color };
    match kind {
        Column::Name => {
            let room = cell.width() - 16.;
            (fitted(ui, title(progress), room), p.name)
        }
        Column::Size if progress.total > 0 => (size(progress.total), p.text),
        Column::Size => ("unknown".into(), quiet(p.muted)),
        Column::State => {
            let color = state_color(ui, progress.phase());
            (state(progress), quiet(color))
        }
        Column::Speed => (speed_text(progress), p.text),
        Column::Done => (String::new(), p.text),
    }
}

/// Cut in the middle when too long, so that the end stays in sight.
fn fitted(ui: &Ui, name: &str, room: f32) -> String {
    let font = egui::TextStyle::Monospace.resolve(ui.style());
    let letter =
        ui.painter()
            .layout_no_wrap("0".into(), font, Color32::PLACEHOLDER);
    shorten(name, (room / letter.size().x).max(12.) as usize)
}

fn cell_text(place: usize, text: String) -> RichText {
    let text = RichText::new(text);
    match place {
        0 => text.monospace(),
        _ => text,
    }
}

fn speed_text(progress: &Progress) -> String {
    let arrow = if progress.finished { "↑" } else { "↓" };
    row_speed(progress)
        .map(|speed| format!("{arrow} {speed:.2} MiB/s"))
        .unwrap_or_default()
}

fn paint_done(ui: &Ui, cell: Rect, progress: &Progress, selected: bool) {
    let Some(part) = part(progress) else { return };
    let p = colors(ui);
    let bar = cell.shrink2(egui::vec2(8., 10.));
    let bar = bar.with_max_x(bar.right() - 46.);
    let words = if bar.width() > 0. {
        let fill = if selected {
            p.on_selection
        } else {
            state_color(ui, progress.phase())
        };
        crate::controls::progress(ui, bar, part, fill);
        cell.with_min_x(bar.right() - 2.)
    } else {
        cell
    };
    let color = if selected { p.on_selection } else { p.text };
    Columns(vec![words]).text(ui, 0, percent(progress).into(), color);
}

fn empty_message(ui: &mut Ui, empty: bool) {
    ui.add_space(8.);
    ui.horizontal(|ui| {
        ui.add_space(8.);
        let text = if empty {
            "This list is empty. Open a magnet link in your browser, \
             or drop .torrent files here."
        } else {
            "No download has these words in its name."
        };
        ui.add(egui::Label::new(egui::RichText::new(text).weak()).wrap());
    });
}

struct RowContext<'a> {
    layout: Layout,
    ids: &'a [u64],
    items: &'a [Item],
}

fn describe(row: &egui::Response, progress: &Progress, selected: bool) {
    row.widget_info(|| {
        let mut text = format!("{}, {}", title(progress), state(progress));
        if part(progress).is_some() {
            text += &format!(", {}", percent(progress));
        }
        egui::WidgetInfo::selected(
            egui::Role::ListBoxOption,
            true,
            selected,
            text,
        )
    });
}

fn row_tip(row: egui::Response, progress: &Progress) {
    row.on_hover_ui(|ui| {
        ui.monospace(RichText::new(title(progress)).color(colors(ui).name));
        ui.label(state(progress));
        if let Some(rates) = &progress.rates {
            ui.label(rates.to_string());
        }
    });
}

impl Table {
    /// Move with the arrows and the like.
    fn keys(&mut self, ui: &Ui, ids: &[u64], page: usize) {
        if ids.is_empty() {
            return;
        }
        let last = ids.len() - 1;
        let at = ids.iter().position(|id| Some(*id) == self.cursor);
        let (to, shift) = ui.input(|i| {
            let to = if i.key_pressed(Key::ArrowDown) {
                Some(at.map_or(0, |a| (a + 1).min(last)))
            } else if i.key_pressed(Key::ArrowUp) {
                Some(at.map_or(last, |a| a.saturating_sub(1)))
            } else if i.key_pressed(Key::PageDown) {
                Some((at.unwrap_or(0) + page).min(last))
            } else if i.key_pressed(Key::PageUp) {
                Some(at.unwrap_or(0).saturating_sub(page))
            } else if i.key_pressed(Key::Home) {
                Some(0)
            } else if i.key_pressed(Key::End) {
                Some(last)
            } else {
                None
            };
            (to, i.modifiers.shift)
        });
        if let Some(to) = to {
            self.go(ids[to], ids, shift, false);
            self.follow = true;
        }
    }

    fn handle_table(
        &mut self,
        ui: &mut Ui,
        id: egui::Id,
        ids: &[u64],
    ) -> (egui::Response, usize) {
        let p = colors(ui);
        let all = ui.available_rect_before_wrap();
        let table = ui.interact(all, id, Sense::click());
        table.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Table, true, "Downloads")
        });
        let line = Stroke::new(LINE, p.border);
        let inside = egui::StrokeKind::Inside;
        ui.painter().rect(all, 0., p.panel, line, inside);
        let page = ((all.height() - TABLE_HEADER) / DOWNLOAD_ROW) as usize;
        if table.has_focus() {
            let filter = egui::EventFilter {
                vertical_arrows: true,
                ..Default::default()
            };
            ui.memory_mut(|m| m.set_focus_lock_filter(id, filter));
            self.keys(ui, ids, page.max(1));
        }
        if table.clicked() {
            self.clear_selection();
            table.request_focus();
        }
        (table, page)
    }

    fn layout(
        &mut self,
        ui: &mut Ui,
        all: Rect,
        scroll: bool,
    ) -> (Layout, Rect) {
        let p = colors(ui);
        let bar = if scroll { SCROLL_BAR } else { 0. };
        let inner = all.shrink(1.);
        let layout = Layout::new(inner.width() - bar, &self.widths);
        let head = inner.with_max_y(inner.top() + TABLE_HEADER);
        ui.painter().rect_filled(head, 0., p.chrome);
        let columns =
            Columns::new(head.with_max_x(head.right() - bar), &layout.widths);
        self.header(ui, &columns.0, &layout.shown);
        ui.painter().hline(
            head.x_range(),
            head.bottom(),
            Stroke::new(LINE, p.border),
        );

        let body = inner.with_min_y(head.bottom() + 1.);
        (layout, body)
    }

    fn show_focus(ui: &Ui, table: &egui::Response) {
        if table.has_focus() && by_keyboard(ui) {
            let line = Stroke::new(MARK_LINE, colors(ui).accent);
            let all = table.rect;
            ui.painter().with_clip_rect(all).rect_stroke(
                all,
                0.,
                line,
                egui::StrokeKind::Inside,
            );
        }
    }

    /// Returns what the user asks for, about the ones that are selected then.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        items: &[Item],
        id: egui::Id,
    ) -> Option<Ask> {
        let rows = self.order(items);
        let ids: Vec<_> = rows.iter().map(|(id, _)| *id).collect();
        self.retain_visible(&ids);
        let (table, page) = self.handle_table(ui, id, &ids);
        let (layout, body) = self.layout(ui, table.rect, rows.len() > page);
        let view = RowContext {
            layout,
            ids: &ids,
            items,
        };
        let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(body));
        let ui = &mut inside;
        ui.spacing_mut().item_spacing.y = 0.;
        if rows.is_empty() {
            empty_message(ui, items.is_empty());
            return None;
        }
        let asked = self.render_rows(ui, &rows, &view, body.height());
        Self::show_focus(ui, &table);
        asked
    }

    fn scroll_area(
        &mut self,
        ui: &Ui,
        ids: &[u64],
        height: f32,
    ) -> egui::ScrollArea {
        let mut area = egui::ScrollArea::vertical()
            .id_salt("downloads")
            .auto_shrink(false);
        if std::mem::take(&mut self.follow) {
            let at = ids.iter().position(|id| Some(*id) == self.cursor);
            let top = at.unwrap_or(0) as f32 * DOWNLOAD_ROW;
            let key = ui.scope_id().with("scrolled");
            let now = ui.data(|d| d.get_temp::<f32>(key)).unwrap_or(0.);
            let least = top + DOWNLOAD_ROW - height;
            area = area
                .vertical_scroll_offset(now.clamp(least.max(0.).min(top), top));
        }
        area
    }
}

impl Table {
    fn render_rows(
        &mut self,
        ui: &mut Ui,
        rows: &[(u64, Progress)],
        view: &RowContext<'_>,
        height: f32,
    ) -> Option<Ask> {
        let mut asked = None;
        let area = self.scroll_area(ui, view.ids, height);
        let key = ui.scope_id().with("scrolled");
        let output =
            area.show_rows(ui, DOWNLOAD_ROW, rows.len(), |ui, range| {
                for (id, progress) in &rows[range] {
                    let ask = self.row(ui, (*id, progress), view);
                    asked = asked.or(ask);
                }
            });
        ui.data_mut(|d| d.insert_temp(key, output.state.clamped_offset().y));
        asked
    }

    fn select_row(
        &mut self,
        ui: &Ui,
        row: &egui::Response,
        id: u64,
        ids: &[u64],
    ) {
        if row.clicked()
            || (row.secondary_clicked() && !self.selected.contains(&id))
        {
            let keys = ui.input(|i| i.modifiers);
            self.go(id, ids, keys.shift, keys.command);
        }
    }

    fn row(
        &mut self,
        ui: &mut Ui,
        (id, progress): (u64, &Progress),
        view: &RowContext<'_>,
    ) -> Option<Ask> {
        let mut ask = None;
        let size_of_row = egui::vec2(ui.available_width(), DOWNLOAD_ROW);
        let (rect, _) = ui.allocate_exact_size(size_of_row, Sense::hover());
        let row =
            ui.interact(rect, ui.scope_id().with(("row", id)), Sense::CLICK);
        self.select_row(ui, &row, id, view.ids);
        if row.double_clicked() {
            ask = Some(Ask::Show);
        }

        let selected = self.selected.contains(&id);
        if view.layout.paint(ui, rect, (id, progress), selected) {
            self.select(id);
            ask = Some(Ask::Remove);
        }
        describe(&row, progress, selected);
        row.context_menu(|ui| self.row_menu(ui, view.items, &mut ask));
        if row.hovered() && ask.is_none() {
            row_tip(row, progress);
        }
        ask
    }

    fn row_menu(&self, ui: &mut Ui, items: &[Item], ask: &mut Option<Ask>) {
        menu_body(ui, 220.);
        let selected = self.selection();
        let offers = Offers::new(items.iter().filter(|i| selected(i)));
        let (run, name, can) = offers.run;
        for (what, name, can, keys) in [
            (Ask::Show, "Show details", Ok(()), "Enter"),
            (run, name, can, "Space"),
            (Ask::OpenFolder, "Open folder", Ok(()), ""),
            (Ask::Remove, "Remove from list", Ok(()), "Delete"),
        ] {
            if menu_command(ui, can, false, [name, keys]) {
                *ask = Some(what);
            }
        }
    }
}

impl Layout {
    fn paint(
        &self,
        ui: &mut Ui,
        rect: Rect,
        (id, progress): (u64, &Progress),
        selected: bool,
    ) -> bool {
        let p = colors(ui);
        let over = ui.rect_contains_pointer(rect);
        if selected {
            ui.painter().rect_filled(rect, 0., p.selection);
        } else if over {
            ui.painter().rect_filled(rect, 0., p.hover);
        }
        let columns = Columns::new(rect, &self.widths);
        self.paint_cells(ui, &columns, progress, (selected, over));
        let close = columns.0[self.shown.len()].shrink(3.);
        let icon = if selected { p.on_selection } else { p.text };
        (over || selected)
            && remove_button(ui, (id, title(progress)), close, icon)
    }
}

#[cfg(test)]
mod tests;
