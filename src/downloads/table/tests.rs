//! Download selection, layout and display regressions.

use super::*;
use crate::transfer::{Phase, Rates};
use egui::{Event, PointerButton};
use std::collections::BTreeSet;

fn pointer_events(button: PointerButton, x: f32) -> [Event; 3] {
    let pos = egui::pos2(x, DOWNLOAD_ROW / 2.);
    let click = |pressed| Event::PointerButton {
        pos,
        button,
        pressed,
        modifiers: Default::default(),
    };
    [Event::PointerMoved(pos), click(true), click(false)]
}

fn click_selected_row(
    ctx: &egui::Context,
    button: PointerButton,
    x: f32,
) -> (Table, Option<Ask>) {
    let items = [1, 2].map(|id| Item::fake(id, Phase::Active, false));
    let mut table = Table::default();
    table.select_all(&items);
    crate::theme::install(ctx);
    let layout = Layout::new(420., &table.widths);
    let progress = items[0].progress();
    let view = RowContext {
        layout,
        ids: &[1, 2],
        items: &items,
    };
    let mut ask = None;
    for event in pointer_events(button, x) {
        let input = egui::RawInput {
            events: vec![event],
            ..Default::default()
        };
        ctx.run_ui(input, |ui| {
            ui.set_width(420.);
            ask = table.row(ui, (1, &progress), &view);
        })
        .drop_without_applying_deltas();
    }
    (table, ask)
}

#[test]
fn remove_button_targets_only_its_own_row() {
    let ctx = egui::Context::default();
    let x = 420. - REMOVE / 2.;
    let (table, ask) = click_selected_row(&ctx, PointerButton::Primary, x);
    assert_eq!(ask, Some(Ask::Remove));
    assert_eq!(table.selected, BTreeSet::from([1]));
}

#[test]
fn context_menu_preserves_the_group_selection() {
    let ctx = egui::Context::default();
    let (table, ask) = click_selected_row(&ctx, PointerButton::Secondary, 30.);
    assert!(egui::Popup::is_any_open(&ctx));
    assert_eq!(ask, None);
    assert_eq!(table.selected, BTreeSet::from([1, 2]));
}

#[test]
fn speed_cell_shows_only_the_current_direction() {
    let mut p = Progress::default();
    assert_eq!(speed_text(&p), "");
    p.rates = Some(Rates {
        down: 2.375,
        up: 0.5,
        peers: 2,
        left: None,
    });
    assert_eq!(speed_text(&p), "↓ 2.38 MiB/s");
    p.finished = true;
    assert_eq!(speed_text(&p), "↑ 0.50 MiB/s");
}

#[test]
fn narrowing_the_window_keeps_names_visible_after_column_resizing() {
    let preferred = [80., 300., 300., 100.];
    let narrow = Layout::new(420., &preferred);
    assert_eq!(narrow.shown, [0, 2, 3]);
    assert!(420. - narrow.widths.iter().sum::<f32>() >= 90.);
    let wide = Layout::new(1100., &preferred);
    assert_eq!(wide.shown, [0, 1, 2, 3, 4]);
    assert_eq!(wide.widths, [80., 300., 300., 100., REMOVE]);
}
