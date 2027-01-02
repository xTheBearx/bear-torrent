//! The page for a single download.

use super::{
    activity_text,
    presentation::{part, percent, state, state_color},
};
use crate::{
    controls::{card, note, progress, Tone},
    list::Item,
    theme::{colors, CARD_MIN, GAP, GAP_GROUP},
    transfer::{Activity, Phase, Progress},
    widgets::{path_label, size},
};
use eframe::egui::{self, Sense, Ui};
use std::time::Duration;

/// Wake only this details view, when its displayed second changes.
fn elapsed_seconds(ui: &Ui, item: &Item) -> u64 {
    let Some(task) = &item.task else { return 0 };
    let elapsed = task.started.elapsed();
    let next = Duration::from_secs(elapsed.as_secs() + 1);
    ui.ctx().request_repaint_after(next - elapsed);
    elapsed.as_secs()
}

/// Everything there is to say about one download after its review.
pub fn details(ui: &mut Ui, item: &Item, p: &Progress) {
    match p.phase() {
        Phase::Failed => {
            note(ui, Tone::Danger, &activity_text(p), None);
        }
        Phase::Finding => {
            let waited = elapsed_seconds(ui, item);
            ui.label(format!("◐ {} · {waited} s", activity_text(p)));
            if waited >= 30 && matches!(p.activity, Activity::Finding) {
                let text =
                    "No peer has sent the details yet. This torrent may have \
                     no active peers. You can keep waiting or cancel.";
                note(ui, Tone::Warning, text, None);
            }
            return;
        }
        _ => {}
    }
    if p.total == 0 {
        return;
    }
    cards(ui, p);
    completion_bar(ui, p);
    facts(ui, item, p);
}

fn speed(p: &Progress) -> (String, String) {
    match (&p.rates, p.finished) {
        (Some(r), false) => {
            let left = r.left.as_ref().map(|l| format!("{l} left"));
            (format!("{:.2} MiB/s", r.down), left.unwrap_or_default())
        }
        _ => (
            "—".into(),
            if p.finished { "nothing left to do" } else { "" }.into(),
        ),
    }
}

fn cards(ui: &mut Ui, p: &Progress) {
    let color = state_color(ui, p.phase());
    ui.horizontal(|ui| {
        let width = ((ui.available_width() - 2. * GAP) / 3.)
            .clamp(120., 1.6 * CARD_MIN);
        let detail = format!("{} of {}", size(p.bytes), size(p.total));
        card(ui, width, color, ["Downloaded", &percent(p), &detail]);
        let idle = colors(ui).idle;
        let (down, left) = speed(p);
        let busy = if p.rates.is_some() { color } else { idle };
        card(ui, width, busy, ["Speed", &down, &left]);
        let up = p.rates.as_ref().map(|r| format!("now {:.2} MiB/s", r.up));
        let up = up.unwrap_or_default();
        card(ui, width, busy, ["Uploaded", &size(p.uploaded), &up]);
    });
}

fn completion_bar(ui: &mut Ui, p: &Progress) {
    let color = state_color(ui, p.phase());
    let bar = egui::vec2(ui.available_width(), 6.);
    let (bar, response) = ui.allocate_exact_size(bar, Sense::hover());
    let part = part(p).unwrap_or(0.);
    progress(ui, bar, part, color);
    response.widget_info(|| {
        let mut info = egui::WidgetInfo::new(egui::Role::ProgressIndicator);
        info.value = Some(f64::from(part));
        info
    });
}

fn facts(ui: &mut Ui, item: &Item, p: &Progress) {
    egui::Grid::new("facts")
        .num_columns(2)
        .spacing([GAP_GROUP, 2.])
        .show(ui, |ui| {
            ui.weak("State");
            ui.label(match p.phase() {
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
