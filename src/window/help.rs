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
    /// How much larger than usual the text is, as a part: 0 is as usual.
    larger: f32,
    /// Where the text was last drawn.
    text: Option<egui::Rect>,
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
fn format(ui: &Ui, style: Style, size: f32) -> TextFormat {
    let p = colors(ui);
    let (font_id, background) = match style {
        Style::Plain => (FontId::proportional(size), Color32::TRANSPARENT),
        Style::Bold => (FontId::new(size, semibold()), Color32::TRANSPARENT),
        Style::Key => (FontId::monospace(size), p.chrome),
    };
    TextFormat {
        font_id,
        background,
        color: p.text,
        ..Default::default()
    }
}

fn line(ui: &mut Ui, size: f32, text: &str) {
    let mut job = LayoutJob::default();
    job.wrap.max_width = ui.available_width();
    for (style, words) in help::pieces(text) {
        let words = match style {
            Style::Key if cfg!(target_os = "macos") => {
                words.replace("Ctrl+", "Cmd+")
            }
            _ => words.to_string(),
        };
        job.append(&words, 0., format(ui, style, size));
    }
    ui.add(egui::Label::new(job).wrap());
}

fn table(ui: &mut Ui, size: f32, name: usize, rows: &[Vec<String>]) {
    let left = ui.available_width() * 0.35;
    egui::Grid::new(("help table", name))
        .striped(true)
        .min_col_width(left)
        .spacing([GAP_GROUP, GAP])
        .show(ui, |ui| {
            // The column names say nothing that the rows do not.
            for row in rows.iter().skip(1) {
                for cell in row {
                    line(ui, size, cell);
                }
                ui.end_row();
            }
        });
}

fn block(ui: &mut Ui, size: f32, name: usize, block: &Block) {
    match block {
        Block::Heading(title) => {
            ui.add_space(GAP);
            ui.label(bold(title, size));
        }
        Block::Words(words) => line(ui, size, words),
        Block::Item(mark, words) => {
            ui.horizontal_top(|ui| {
                ui.label(egui::RichText::new(mark).size(size));
                ui.vertical(|ui| line(ui, size, words));
            });
        }
        Block::Table(rows) => table(ui, size, name, rows),
    }
}

fn page(ui: &mut Ui, zoom: f32, number: usize, topic: &Topic) {
    // Each topic starts at its top.
    egui::ScrollArea::vertical()
        .id_salt(("help page", number))
        .auto_shrink(false)
        .show(ui, |ui| {
            // Never wider than the window, so that large text wraps inside it.
            ui.set_max_width(ui.available_width().min(HELP_PAGE * zoom));
            ui.label(bold(&topic.title, FIGURE * zoom));
            for (i, part) in topic.blocks.iter().enumerate() {
                block(ui, BODY * zoom, i, part);
            }
        });
}

impl Help {
    /// Takes Ctrl and the wheel for the text alone when the pointer is over it.
    pub fn zoom(&mut self, ctx: &egui::Context, by: f32) -> bool {
        let at = ctx.input(|i| i.pointer.hover_pos());
        let over = at
            .zip(self.text)
            .is_some_and(|(at, text)| text.contains(at));
        if over {
            self.larger = ((1. + self.larger) * by).clamp(0.75, 3.) - 1.;
        }
        over
    }

    /// Puts the text back to its usual size when the pointer is over it.
    pub fn reset_zoom(&mut self, ctx: &egui::Context) -> bool {
        let over = self.zoom(ctx, 1.);
        if over {
            self.larger = 0.;
        }
        over
    }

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
            self.text = Some(ui.max_rect());
            if let Some(topic) = topics.get(self.topic) {
                page(ui, 1. + self.larger, self.topic, topic);
            }
        });
    }
}

#[cfg(test)]
mod tests;
