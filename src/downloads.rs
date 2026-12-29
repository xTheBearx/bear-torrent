//! The table of downloads, and the page of one.

use crate::{
    controls::*,
    list::Item,
    theme::*,
    transfer::{Phase, Progress},
    widgets::{path_label, size},
};
use eframe::egui::{self, Key, Rect, RichText, Sense, Stroke, Ui};
use std::{
    cmp::Ordering,
    collections::{BTreeSet, HashSet},
};

/// What the user wants to do with some of the downloads.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Ask {
    Show,
    Pause,
    Resume,
    Remove,
    OpenFolder,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Column {
    Name,
    Size,
    Done,
    State,
    Speed,
}

const COLUMNS: [(Column, &str); 5] = [
    (Column::Name, "Name"),
    (Column::Size, "Size"),
    (Column::Done, "Done"),
    (Column::State, "State"),
    (Column::Speed, "Speed"),
];
const REMOVE: f32 = 26.;

pub struct Table {
    selected: BTreeSet<u64>,
    /// Where a selection with Shift begins, and where it ends.
    anchor: Option<u64>,
    cursor: Option<u64>,
    /// The column, and whether the largest goes first. Otherwise the newest.
    sort: Option<(Column, bool)>,
    pub filter: String,
    /// Of every column but the first, which takes the rest.
    widths: [f32; 4],
    /// The cursor moved, and must be in sight.
    follow: bool,
}

impl Default for Table {
    fn default() -> Self {
        Self {
            selected: BTreeSet::new(),
            anchor: None,
            cursor: None,
            sort: None,
            filter: String::new(),
            widths: [80., 136., 170., 100.],
            follow: false,
        }
    }
}

pub fn state_color(ui: &Ui, phase: Phase) -> egui::Color32 {
    let c = colors(ui);
    match phase {
        Phase::Failed => c.fail,
        Phase::Complete => c.pass,
        Phase::Review => c.warn,
        Phase::Paused | Phase::Stopped => c.idle,
        Phase::Finding | Phase::Active => c.accent,
    }
}

/// The state in words, with the sign that goes with it.
fn state(p: &Progress) -> String {
    let sign = match p.phase {
        Phase::Failed => "✕ ",
        Phase::Complete => "✓ ",
        Phase::Review => "⚠ ",
        Phase::Finding => "◐ ",
        _ => "",
    };
    format!("{sign}{}", p.status)
}

pub fn title(p: &Progress) -> &str {
    if p.title.is_empty() {
        "New torrent"
    } else {
        &p.title
    }
}

/// How much is there, once something was asked for.
fn part(p: &Progress) -> Option<f32> {
    let begun = !matches!(p.phase, Phase::Finding | Phase::Review);
    if !begun || p.total == 0 {
        return None;
    }
    Some(p.bytes as f32 / p.total as f32)
}

/// Only the bar uses floating point. A single byte left must still show 99 %.
fn percent(p: &Progress) -> String {
    let n = (100 * u128::from(p.bytes))
        .checked_div(u128::from(p.total))
        .unwrap_or_default()
        .min(100);
    format!("{n} %")
}

pub fn can_pause(p: &Progress) -> bool {
    p.phase == Phase::Active && p.ready
}

fn matches_filter(p: &Progress, filter: &str) -> bool {
    filter.is_empty() || title(p).to_lowercase().contains(filter)
}

fn compare(a: &Progress, b: &Progress, column: Column) -> Ordering {
    let speed = |p: &Progress| p.rates.as_ref().map_or(-1., |r| r.speed);
    let part = |p: &Progress| part(p).unwrap_or(-1.);
    match column {
        Column::Name => title(a).to_lowercase().cmp(&title(b).to_lowercase()),
        Column::Size => a.total.cmp(&b.total),
        Column::Done => part(a).total_cmp(&part(b)),
        Column::State => a.status.cmp(&b.status),
        Column::Speed => speed(a).total_cmp(&speed(b)),
    }
}

/// What can be done now with these downloads, and else why not.
pub struct Offers {
    /// Pause, resume or try again.
    pub run: (Ask, &'static str, Result<(), &'static str>),
    pub any: Result<(), &'static str>,
}

impl Offers {
    pub fn new<'a>(items: impl Iterator<Item = &'a Item>) -> Self {
        let all: Vec<_> = items.map(Item::progress).collect();
        let is = |phases: &[Phase]| all.iter().find(|p| phases.contains(&p.phase));
        let run = if all.iter().any(can_pause) {
            (Ask::Pause, "Pause", Ok(()))
        } else if is(&[Phase::Active]).is_some() {
            (
                Ask::Pause,
                "Pause",
                Err("No selected download is ready to pause."),
            )
        } else if is(&[Phase::Paused, Phase::Stopped]).is_some() {
            (Ask::Resume, "Resume", Ok(()))
        } else if is(&[Phase::Failed]).is_some() {
            (Ask::Resume, "Try again", Ok(()))
        } else if all.is_empty() {
            (Ask::Pause, "Pause", Err("Select a download first."))
        } else {
            (Ask::Pause, "Pause", Err("There is nothing to pause."))
        };
        let any = (!all.is_empty()).then_some(());
        Self {
            run,
            any: any.ok_or("Select a download first."),
        }
    }
}

impl Table {
    /// Toolbar and keyboard commands can run before the next table draw.
    /// Check visibility here too, including while a title is still changing.
    pub fn selection(&self) -> impl Fn(&Item) -> bool + '_ {
        let filter = self.filter.trim().to_lowercase();
        move |item| {
            self.selected.contains(&item.id)
                && (filter.is_empty() || matches_filter(&item.progress(), &filter))
        }
    }

    /// The downloads to show, in their order.
    fn order(&self, items: &[Item]) -> Vec<(u64, Progress)> {
        let filter = self.filter.trim().to_lowercase();
        let all = items.iter().rev().map(|i| (i.id, i.progress()));
        let mut all: Vec<_> = all.filter(|(_, p)| matches_filter(p, &filter)).collect();
        if let Some((column, down)) = self.sort {
            all.sort_by(|(_, a), (_, b)| {
                let order = compare(a, b, column);
                if down {
                    order.reverse()
                } else {
                    order
                }
            });
        }
        all
    }

    pub fn select(&mut self, id: u64) {
        self.selected = BTreeSet::from([id]);
        (self.anchor, self.cursor) = (Some(id), Some(id));
        self.follow = true;
    }

    pub fn select_all(&mut self, items: &[Item]) {
        self.selected = self.order(items).iter().map(|(id, _)| *id).collect();
    }

    /// A click or a key goes to this one.
    fn go(&mut self, id: u64, ids: &[u64], extend: bool, toggle: bool) {
        let at = |id: Option<u64>| ids.iter().position(|i| Some(*i) == id);
        if let (true, Some(from), Some(to)) = (extend, at(self.anchor), at(Some(id))) {
            self.selected = ids[from.min(to)..=from.max(to)].iter().copied().collect();
        } else if toggle {
            if !self.selected.remove(&id) {
                self.selected.insert(id);
            }
            self.anchor = Some(id);
        } else {
            self.selected = BTreeSet::from([id]);
            self.anchor = Some(id);
        }
        self.cursor = Some(id);
    }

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

    fn header(&mut self, ui: &mut Ui, columns: &Columns, shown: &[usize]) {
        let p = colors(ui);
        for (place, column) in shown.iter().enumerate() {
            let (kind, name) = COLUMNS[*column];
            let cell = columns.0[place];
            let title = ui.interact(cell, ui.scope_id().with(("title", column)), Sense::CLICK);
            let sorted = self.sort.filter(|(c, _)| *c == kind);
            if title.clicked() {
                self.sort = match sorted {
                    None => Some((kind, false)),
                    Some((_, false)) => Some((kind, true)),
                    Some((_, true)) => None,
                };
            }
            let text = match sorted {
                None => name.into(),
                Some((_, false)) => format!("{name} ▴"),
                Some((_, true)) => format!("{name} ▾"),
            };
            table_title(ui, cell, &text);
            if place == 0 {
                continue;
            }
            let line = Stroke::new(LINE, p.border);
            ui.painter().vline(cell.left(), cell.y_range(), line);
            let x = cell.left() - 3.0..=cell.left() + 3.;
            let edge = Rect::from_x_y_ranges(x, cell.y_range());
            let edge = ui.interact(edge, ui.scope_id().with(("edge", column)), Sense::DRAG);
            if edge.dragged() {
                let width = &mut self.widths[column - 1];
                *width = (*width - edge.drag_delta().x).clamp(50., 300.);
            }
            edge.on_hover_and_drag_cursor(egui::CursorIcon::ResizeHorizontal);
        }
    }

    /// Returns what the user asks for, about the ones that are selected then.
    pub fn show(&mut self, ui: &mut Ui, items: &[Item], id: egui::Id) -> Option<Ask> {
        let p = colors(ui);
        let rows = self.order(items);
        let ids: Vec<_> = rows.iter().map(|(id, _)| *id).collect();
        if !self.selected.is_empty() {
            let visible: HashSet<_> = ids.iter().copied().collect();
            self.selected.retain(|id| visible.contains(id));
        }
        let all = ui.available_rect_before_wrap();
        let table = ui.interact(all, id, Sense::click());
        table.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Table, true, "Downloads"));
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
            self.keys(ui, &ids, page.max(1));
        }
        if table.clicked() {
            self.selected.clear();
            table.request_focus();
        }

        // The first column needs some room, so others go when the window is narrow.
        let mut shown = vec![0, 1, 2, 3, 4];
        for drop in [4, 1] {
            let used: f32 = shown[1..].iter().map(|c| self.widths[c - 1]).sum();
            if all.width() - used - REMOVE < 150. {
                shown.retain(|c| *c != drop);
            }
        }
        let mut widths: Vec<_> = shown[1..].iter().map(|c| self.widths[c - 1]).collect();
        widths.push(REMOVE);
        let bar = if rows.len() > page { SCROLL_BAR } else { 0. };
        let inner = all.shrink(1.);
        let head = inner.with_max_y(inner.top() + TABLE_HEADER);
        ui.painter().rect_filled(head, 0., p.chrome);
        let columns = Columns::new(head.with_max_x(head.right() - bar), &widths);
        self.header(ui, &columns, &shown);
        ui.painter()
            .hline(head.x_range(), head.bottom(), Stroke::new(LINE, p.border));

        let body = inner.with_min_y(head.bottom() + 1.);
        let mut asked = None;
        let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(body));
        let ui = &mut inside;
        ui.spacing_mut().item_spacing.y = 0.;
        if rows.is_empty() {
            ui.add_space(8.);
            ui.horizontal(|ui| {
                ui.add_space(8.);
                let text = if items.is_empty() {
                    "This list is empty. Open a magnet link in your browser, or drop .torrent \
                     files here."
                } else {
                    "No download has these words in its name."
                };
                ui.add(egui::Label::new(egui::RichText::new(text).weak()).wrap());
            });
            return None;
        }
        let mut area = egui::ScrollArea::vertical()
            .id_salt("downloads")
            .auto_shrink(false);
        if std::mem::take(&mut self.follow) {
            let at = ids.iter().position(|id| Some(*id) == self.cursor);
            let top = at.unwrap_or(0) as f32 * DOWNLOAD_ROW;
            let key = ui.scope_id().with("scrolled");
            let now = ui.data(|d| d.get_temp::<f32>(key)).unwrap_or(0.);
            let least = top + DOWNLOAD_ROW - body.height();
            area = area.vertical_scroll_offset(now.clamp(least.max(0.).min(top), top));
        }
        let key = ui.scope_id().with("scrolled");
        let output = area.show_rows(ui, DOWNLOAD_ROW, rows.len(), |ui, range| {
            for (id, progress) in &rows[range] {
                let ask = self.row(ui, *id, progress, &ids, &shown, &widths, items);
                asked = asked.or(ask);
            }
        });
        ui.data_mut(|d| d.insert_temp(key, output.state.clamped_offset().y));
        if table.has_focus() && by_keyboard(ui) {
            // Where the keyboard is.
            let line = Stroke::new(MARK_LINE, p.accent);
            ui.painter()
                .with_clip_rect(all)
                .rect_stroke(all, 0., line, egui::StrokeKind::Inside);
        }
        asked
    }

    #[allow(clippy::too_many_arguments)]
    fn row(
        &mut self,
        ui: &mut Ui,
        id: u64,
        progress: &Progress,
        ids: &[u64],
        shown: &[usize],
        widths: &[f32],
        items: &[Item],
    ) -> Option<Ask> {
        let p = colors(ui);
        let mut ask = None;
        let size_of_row = egui::vec2(ui.available_width(), DOWNLOAD_ROW);
        let (rect, _) = ui.allocate_exact_size(size_of_row, Sense::hover());
        let row = ui.interact(rect, ui.scope_id().with(("row", id)), Sense::CLICK);
        if row.clicked() || (row.secondary_clicked() && !self.selected.contains(&id)) {
            let keys = ui.input(|i| i.modifiers);
            self.go(id, ids, keys.shift, keys.command);
        }
        if row.double_clicked() {
            ask = Some(Ask::Show);
        }
        let selected = self.selected.contains(&id);
        let over = ui.rect_contains_pointer(rect);
        if selected {
            ui.painter().rect_filled(rect, 0., p.selection);
        } else if over {
            ui.painter().rect_filled(rect, 0., p.hover);
        }
        let shade = |color| match (selected, over && color == p.muted) {
            (true, _) => p.on_selection,
            (_, true) => p.text,
            _ => color,
        };
        let columns = Columns::new(rect, widths);
        for (place, column) in shown.iter().enumerate() {
            let cell = columns.0[place];
            let (text, color) = match COLUMNS[*column].0 {
                Column::Name => (title(progress).to_owned(), p.name),
                Column::Size if progress.total > 0 => (size(progress.total), p.text),
                Column::Size => (String::new(), p.text),
                Column::State => (state(progress), state_color(ui, progress.phase)),
                Column::Speed => {
                    let rates = progress.rates.as_ref();
                    let text = rates.map(|r| match progress.finished {
                        true => format!("↑ {}", r.up),
                        false => format!("↓ {}", r.down),
                    });
                    (text.unwrap_or_default(), p.text)
                }
                Column::Done => {
                    let Some(part) = part(progress) else { continue };
                    let bar = cell.shrink2(egui::vec2(8., 10.));
                    let bar = bar.with_max_x(bar.right() - 46.);
                    let fill = match selected {
                        true => p.on_selection,
                        false => state_color(ui, progress.phase),
                    };
                    crate::controls::progress(ui, bar, part, fill);
                    let words = cell.with_min_x(bar.right() - 2.);
                    let words = Columns(vec![words]);
                    words.text(ui, 0, percent(progress).into(), shade(p.text));
                    continue;
                }
            };
            let text = RichText::new(text);
            let text = match place {
                0 => text.monospace(),
                _ => text,
            };
            columns.text(ui, place, text, shade(color));
        }
        let close = columns.0[shown.len()].shrink(3.);
        if over || selected {
            let close = ui.interact(close, ui.scope_id().with(("remove", id)), Sense::CLICK);
            if close.hovered() {
                let line = Stroke::new(LINE, p.button_border);
                let inside = egui::StrokeKind::Inside;
                ui.painter().rect(close.rect, 2., p.button, line, inside);
            }
            let color = if close.hovered() {
                p.text
            } else {
                shade(p.muted)
            };
            let font = egui::FontId::proportional(BODY);
            let middle = egui::Align2::CENTER_CENTER;
            ui.painter()
                .text(close.rect.center(), middle, "✕", font, color);
            let close = close.on_hover_text("Take it off the list. The files are kept. (Delete)");
            if close.clicked() {
                self.selected = BTreeSet::from([id]);
                ask = Some(Ask::Remove);
            }
        }
        row.widget_info(|| {
            let mut text = format!("{}, {}", title(progress), state(progress));
            if part(progress).is_some() {
                text += &format!(", {}", percent(progress));
            }
            egui::WidgetInfo::selected(egui::Role::ListBoxOption, true, selected, text)
        });
        row.context_menu(|ui| {
            menu_body(ui, 220.);
            let selected = self.selection();
            let offers = Offers::new(items.iter().filter(|i| selected(i)));
            let (run, name, can) = offers.run;
            for (what, name, enabled, keys) in [
                (Ask::Show, "Show details", true, "Enter"),
                (run, name, can.is_ok(), "Space"),
                (Ask::OpenFolder, "Open folder", true, ""),
                (Ask::Remove, "Remove from list", true, "Delete"),
            ] {
                if menu_row(ui, enabled, false, name, keys) {
                    ask = Some(what);
                }
            }
        });
        if row.hovered() && ask.is_none() {
            row.on_hover_ui(|ui| {
                ui.monospace(RichText::new(title(progress)).color(p.name));
                ui.label(state(progress));
                if let Some(rates) = &progress.rates {
                    ui.label(rates.to_string());
                }
            });
        }
        ask
    }
}

/// Everything there is to say about one download after its review.
pub fn details(ui: &mut Ui, item: &Item, p: &Progress) {
    match p.phase {
        Phase::Failed => {
            note(ui, Tone::Danger, &p.status, None);
        }
        Phase::Finding => {
            let started = item.task.as_ref().map(|t| t.started.elapsed().as_secs());
            let waited = started.unwrap_or(0);
            ui.label(format!("◐ {} · {waited} s", p.status));
            if waited >= 30 {
                let text = "No peer has sent the details yet. This torrent may have no active \
                            peers. You can keep waiting or cancel.";
                note(ui, Tone::Warning, text, None);
            }
            return;
        }
        _ => {}
    }
    if p.total == 0 {
        return;
    }
    let color = state_color(ui, p.phase);
    ui.horizontal(|ui| {
        let width = ((ui.available_width() - 2. * GAP) / 3.).clamp(120., 1.6 * CARD_MIN);
        let detail = format!("{} of {}", size(p.bytes), size(p.total));
        card(ui, width, color, "Downloaded", &percent(p), &detail);
        let idle = colors(ui).idle;
        let (down, left) = match (&p.rates, p.finished) {
            (Some(r), false) => {
                let left = r.left.as_ref().map(|l| format!("{l} left"));
                (r.down.as_str(), left.unwrap_or_default())
            }
            _ => (
                "—",
                if p.finished { "nothing left to do" } else { "" }.into(),
            ),
        };
        let busy = if p.rates.is_some() { color } else { idle };
        card(ui, width, busy, "Speed", down, &left);
        let up = p.rates.as_ref().map(|r| format!("now {}", r.up));
        let up = up.unwrap_or_default();
        card(ui, width, busy, "Uploaded", &size(p.uploaded), &up);
    });
    let bar = egui::vec2(ui.available_width(), 6.);
    let (bar, response) = ui.allocate_exact_size(bar, Sense::hover());
    let part = part(p).unwrap_or(0.);
    crate::controls::progress(ui, bar, part, color);
    response.widget_info(|| {
        let mut info = egui::WidgetInfo::new(egui::Role::ProgressIndicator);
        info.value = Some(f64::from(part));
        info
    });
    egui::Grid::new("facts")
        .num_columns(2)
        .spacing([GAP_GROUP, 2.])
        .show(ui, |ui| {
            ui.weak("State");
            ui.label(match p.phase {
                Phase::Failed => "✕ Failed".into(),
                _ => state(p),
            });
            ui.end_row();
            if let Some(rates) = &p.rates {
                ui.weak("Peers");
                ui.label(rates.peers.to_string());
                ui.end_row();
            }
            ui.weak("Saved to");
            path_label(ui, &item.job.folder);
            ui.end_row();
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_are_filtered_sorted_and_selected() {
        let phases = [Phase::Active, Phase::Failed, Phase::Complete, Phase::Active];
        let items: Vec<_> = (1..)
            .zip(phases)
            .map(|(id, phase)| Item::fake(id, phase, false))
            .collect();
        let mut table = Table::default();
        let ids = |t: &Table| t.order(&items).iter().map(|r| r.0).collect::<Vec<_>>();
        assert_eq!(ids(&table), [4, 3, 2, 1]);
        // Equal ones keep their order.
        table.sort = Some((Column::Name, false));
        assert_eq!(ids(&table), [4, 3, 2, 1]);
        let (mut small, mut large) = (items[0].progress(), items[0].progress());
        (small.total, large.total) = (1, 2);
        assert_eq!(compare(&small, &large, Column::Size), Ordering::Less);
        (small.phase, large.phase) = (Phase::Finding, Phase::Active);
        (small.bytes, large.bytes) = (1, 0);
        assert_eq!(compare(&small, &large, Column::Done), Ordering::Less);
        table.sort = None;
        table.filter = " FAK ".into();
        assert_eq!(ids(&table).len(), 4);
        table.filter = "nothing".into();
        assert!(ids(&table).is_empty());

        let all = [4, 3, 2, 1];
        let chosen = |t: &Table| t.selected.iter().copied().collect::<Vec<_>>();
        table.go(3, &all, false, false);
        table.go(1, &all, true, false);
        assert_eq!(chosen(&table), [1, 2, 3]);
        table.go(4, &all, true, false);
        assert_eq!(chosen(&table), [3, 4]);
        table.go(3, &all, false, true);
        assert_eq!(chosen(&table), [4]);
        table.go(1, &all, false, false);
        assert_eq!(chosen(&table), [1]);
    }

    #[test]
    fn the_buttons_fit_what_is_selected() {
        let offer = |phases: &[Phase]| {
            let items: Vec<_> = phases.iter().map(|p| Item::fake(1, *p, false)).collect();
            let offers = Offers::new(items.iter());
            (offers.run.0, offers.run.1, offers.any.is_ok())
        };
        use Phase::*;
        assert_eq!(offer(&[]), (Ask::Pause, "Pause", false));
        assert_eq!(offer(&[Stopped, Active]), (Ask::Pause, "Pause", true));
        assert_eq!(offer(&[Failed, Paused]), (Ask::Resume, "Resume", true));
        assert_eq!(offer(&[Complete, Failed]), (Ask::Resume, "Try again", true));
    }

    #[test]
    fn review_regression_percentage() {
        let mut p = Progress {
            phase: Phase::Active,
            ..Default::default()
        };
        assert_eq!(part(&p), None);
        assert_eq!(percent(&p), "0 %");
        p.total = 4;
        p.bytes = 1;
        assert_eq!(part(&p), Some(0.25));
        for size in [1 << 30, u64::MAX] {
            p.total = size;
            p.bytes = size - 1;
            assert_eq!(percent(&p), "99 %");
            p.bytes = size;
            assert_eq!(percent(&p), "100 %");
        }
    }
}
