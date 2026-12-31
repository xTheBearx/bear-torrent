//! The help view: search and topics at the left, the chosen topic beside them.

use super::*;
use crate::help::{self, Block, Style, Topic};
use eframe::egui::{
    text::LayoutJob, Color32, FontId, Frame, Margin, TextFormat, Ui,
};

/// What the help view remembers.
#[derive(Default)]
pub(super) struct Help {
    pub topic: usize,
    pub search: String,
}

/// How the contents are drawn this time.
#[derive(Clone, Copy)]
struct Shape {
    narrow: bool,
    /// Give the keyboard to the search field.
    focus: bool,
}

pub(super) fn search_id() -> egui::Id {
    egui::Id::unique("search help")
}

/// How a piece of a line is written.
fn format(ui: &Ui, style: Style) -> TextFormat {
    let p = colors(ui);
    let (font_id, background) = match style {
        Style::Plain => (FontId::proportional(BODY), Color32::TRANSPARENT),
        Style::Bold => (FontId::new(BODY, semibold()), Color32::TRANSPARENT),
        Style::Key => (FontId::monospace(BODY), p.chrome),
    };
    TextFormat {
        font_id,
        background,
        color: p.text,
        ..Default::default()
    }
}

fn line(ui: &mut Ui, text: &str) {
    let mut job = LayoutJob::default();
    job.wrap.max_width = ui.available_width();
    for (style, words) in help::pieces(text) {
        let words = match style {
            Style::Key if cfg!(target_os = "macos") => {
                words.replace("Ctrl+", "Cmd+")
            }
            _ => words.to_string(),
        };
        job.append(&words, 0., format(ui, style));
    }
    ui.add(egui::Label::new(job).wrap());
}

fn table(ui: &mut Ui, name: usize, rows: &[Vec<String>]) {
    let left = ui.available_width() * 0.35;
    egui::Grid::new(("help table", name))
        .striped(true)
        .min_col_width(left)
        .spacing([GAP_GROUP, GAP])
        .show(ui, |ui| {
            // The column names say nothing that the rows do not.
            for row in rows.iter().skip(1) {
                for cell in row {
                    line(ui, cell);
                }
                ui.end_row();
            }
        });
}

fn block(ui: &mut Ui, name: usize, block: &Block) {
    match block {
        Block::Heading(title) => {
            ui.add_space(GAP);
            ui.label(bold(title, BODY));
        }
        Block::Words(words) => line(ui, words),
        Block::Item(mark, words) => {
            ui.horizontal_top(|ui| {
                ui.label(mark);
                ui.vertical(|ui| line(ui, words));
            });
        }
        Block::Table(rows) => table(ui, name, rows),
    }
}

fn page(ui: &mut Ui, number: usize, topic: &Topic) {
    // Each topic starts at its top.
    egui::ScrollArea::vertical()
        .id_salt(("help page", number))
        .auto_shrink(false)
        .show(ui, |ui| {
            ui.set_max_width(HELP_PAGE.min(ui.available_width()));
            ui.label(bold(&topic.title, FIGURE));
            for (i, part) in topic.blocks.iter().enumerate() {
                block(ui, i, part);
            }
        });
}

impl Help {
    /// The topics that hold what is typed, keeping one of them chosen.
    fn found(&mut self, topics: &[Topic]) -> Vec<usize> {
        let found: Vec<_> = (0..topics.len())
            .filter(|&i| topics[i].has(&self.search))
            .collect();
        if !found.contains(&self.topic) {
            self.topic = found.first().copied().unwrap_or(0);
        }
        found
    }

    fn search_field(&mut self, ui: &mut Ui, focus: bool) {
        let edit = egui::TextEdit::singleline(&mut self.search)
            .hint_text("Search help")
            .desired_width(f32::INFINITY);
        let edit = field(ui, edit, search_id());
        if focus {
            edit.request_focus();
        }
    }

    fn list(&mut self, ui: &mut Ui, topics: &[Topic], found: &[usize]) {
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.;
            for &i in found {
                if side_row(ui, i == self.topic, &topics[i].title) {
                    self.topic = i;
                }
            }
        });
    }

    /// In a narrow window the topics drop down instead.
    fn drop_list(&mut self, ui: &mut Ui, topics: &[Topic], found: &[usize]) {
        ui.horizontal(|ui| {
            let label = ui.label("Topic");
            let width = ui.available_width();
            let title = |i: &usize| topics[*i].title.clone();
            drop_down(ui, (&label, width), &mut self.topic, (found, title));
        });
    }

    /// Search, then the topics: a list, or in a narrow window a drop-down.
    fn contents(&mut self, ui: &mut Ui, topics: &[Topic], shape: Shape) {
        self.search_field(ui, shape.focus);
        let found = self.found(topics);
        if found.is_empty() {
            ui.weak("No topic has these words.");
        } else if shape.narrow {
            self.drop_list(ui, topics, &found);
        } else {
            self.list(ui, topics, &found);
        }
    }

    pub fn show(&mut self, ui: &mut Ui, focus: bool) {
        let p = colors(ui);
        let topics = help::topics(help::TEXT);
        let narrow = ui.available_width() < HELP_NARROW;
        let shape = Shape { narrow, focus };
        let side = Frame::new().fill(p.panel).inner_margin(Margin::same(8));
        let panel = if narrow {
            egui::Panel::top("help contents")
        } else {
            egui::Panel::left("help topics").exact_size(HELP_SIDE)
        };
        panel
            .frame(side)
            .show(ui, |ui| self.contents(ui, &topics, shape));
        let fill = Frame::new()
            .fill(p.window)
            .inner_margin(Margin::symmetric(16, 12));
        egui::CentralPanel::default().frame(fill).show(ui, |ui| {
            if let Some(topic) = topics.get(self.topic) {
                page(ui, self.topic, topic);
            }
        });
    }
}

#[cfg(test)]
mod tests;
