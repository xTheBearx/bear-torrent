//! Commands, including actions with asynchronous feedback.

use super::line;
use crate::theme::{colors, OUTCOME};
use eframe::egui::{self, Color32, Response, RichText, Stroke, Ui};

/// Words in `disabled` when it cannot be used.
pub fn button(
    ui: &mut Ui,
    enabled: bool,
    text: impl Into<RichText>,
) -> Response {
    let mut text = text.into();
    if !enabled {
        text = text.color(colors(ui).disabled);
    }
    ui.add_enabled(enabled, egui::Button::new(text))
}

/// The one button in a bar that goes on with the work.
pub fn main_button(ui: &mut Ui, enabled: bool, text: &str) -> Response {
    let accent = colors(ui).accent;
    ui.scope(|ui| {
        let w = &mut ui.visuals_mut().widgets;
        for state in [&mut w.inactive, &mut w.hovered, &mut w.active] {
            state.fg_stroke.color = accent;
            state.bg_stroke.color = accent;
        }
        button(ui, enabled, text)
    })
    .inner
}

/// A command in a bar: only words, until the mouse is over it.
pub fn tool(ui: &mut Ui, enabled: bool, text: impl Into<RichText>) -> Response {
    let p = colors(ui);
    ui.scope(|ui| {
        ui.spacing_mut().button_padding = egui::vec2(6., 3.);
        let w = &mut ui.visuals_mut().widgets;
        w.inactive.weak_bg_fill = Color32::TRANSPARENT;
        w.inactive.bg_stroke = Stroke::NONE;
        w.hovered.weak_bg_fill = p.hover;
        button(ui, enabled, text)
    })
    .inner
}

/// A button whose work goes on in the background, and that says how it ended.
#[derive(Default, Clone, Copy, PartialEq, Debug)]
pub enum Work {
    #[default]
    Idle,
    Running,
    /// Since when, in the window's time.
    Ended {
        ok: bool,
        at: f64,
    },
}

fn filled(ui: &mut Ui, text: String, color: Color32) {
    let p = colors(ui);
    ui.scope(|ui| {
        let w = &mut ui.visuals_mut().widgets;
        for state in [&mut w.inactive, &mut w.hovered] {
            state.weak_bg_fill = color;
            state.bg_stroke = line(color);
        }
        let _ = ui.button(RichText::new(text).color(p.on_state));
    });
}

fn running_button(ui: &mut Ui, now: f64, running: &str) {
    ui.ctx().request_repaint_after_secs(0.11);
    // The half circle turns.
    let turn = ["◐", "◓", "◑", "◒"][(now / 0.11) as usize % 4];
    let text = RichText::new(format!("{turn} {running}"));
    let muted = colors(ui).muted;
    ui.add_enabled(false, egui::Button::new(text.color(muted)));
}

pub fn work_button(
    ui: &mut Ui,
    work: &mut Work,
    enabled: bool,
    words: [&str; 4],
) -> bool {
    let [idle, running, done, failed] = words;
    let p = colors(ui);
    let now = ui.input(|i| i.time);
    match *work {
        Work::Running => {
            running_button(ui, now, running);
        }
        Work::Ended { ok, at } if now - at < f64::from(OUTCOME) => {
            ui.ctx().request_repaint_after_secs(OUTCOME);
            match ok {
                true => filled(ui, format!("✓ {done}"), p.pass),
                false => filled(ui, format!("✕ {failed}"), p.fail),
            }
        }
        _ => {
            *work = Work::Idle;
            return button(ui, enabled, idle).clicked();
        }
    }
    false
}
