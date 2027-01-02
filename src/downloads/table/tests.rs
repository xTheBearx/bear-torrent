//! Download selection, layout and display regressions.

use super::*;
use crate::transfer::{Phase, Rates};
use egui::{Event, PointerButton};
use std::collections::BTreeSet;
use std::time::Duration;

mod pointer;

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

fn named_item(id: u64, title: &str) -> Item {
    let mut item = Item::fake(id, Phase::Paused, false);
    let task = item.task.as_mut().unwrap();
    let mut p = task.progress.borrow().clone();
    p.title = title.into();
    task.progress = tokio::sync::watch::channel(p).1;
    item
}

fn check_slices(table: &Table, items: &[Item], ids: &[u64]) {
    let rows = Rows::new(table, items);
    assert_eq!(rows.ids(), ids);
    let expected: Vec<_> = table
        .order(items)
        .into_iter()
        .map(|(id, p)| (id, p.title))
        .collect();
    assert_eq!(expected.len(), ids.len());
    // Include empty windows at both boundaries and interior scroll ranges.
    for start in 0..=ids.len() {
        for end in start..=ids.len() {
            let mut seen = Vec::new();
            rows.visit(start..end, |id, p| seen.push((id, p.title.clone())));
            assert_eq!(seen, expected[start..end]);
        }
    }
}

#[test]
fn visible_rows_match_selection_ids_and_full_order() {
    let items = [
        named_item(2, "B report"),
        named_item(6, "A"),
        named_item(13, "A report"),
        named_item(27, "B report"),
    ];
    let mut table = Table::default();
    check_slices(&table, &[], &[]);
    check_slices(&table, &items, &[27, 13, 6, 2]);
    table.filter = "  ".into();
    assert!(matches!(Rows::new(&table, &items), Rows::NewestFirst(_)));
    check_slices(&table, &items, &[27, 13, 6, 2]);
    table.filter = " REPort ".into();
    check_slices(&table, &items, &[27, 13, 2]);
    table.sort_by(Column::Name);
    check_slices(&table, &items, &[13, 27, 2]);
    table.filter.clear();
    check_slices(&table, &items, &[6, 13, 27, 2]);
    table.filter = "missing".into();
    check_slices(&table, &items, &[]);
}

fn hover_input(ms: u32, row: Option<f32>) -> egui::RawInput {
    let moved =
        row.map(|y| Event::PointerMoved(egui::pos2(30., y * DOWNLOAD_ROW)));
    egui::RawInput {
        time: Some(f64::from(ms) / 1000.),
        events: moved.into_iter().collect(),
        ..Default::default()
    }
}

fn hover_frame(
    ctx: &egui::Context,
    table: &mut Table,
    input: egui::RawInput,
) -> (Duration, [bool; 3]) {
    let ids = [2, 6, 13];
    let items = ids.map(|id| Item::fake(id, Phase::Paused, false));
    let layout = Layout::new(420., &table.widths);
    let view = RowContext {
        layout,
        ids: &ids,
        items: &items,
    };
    let mut widgets = [egui::Id::NULL; 3];
    let output = ctx.run_ui(input, |ui| {
        ui.set_width(420.);
        ui.spacing_mut().item_spacing.y = 0.;
        for (widget, item) in widgets.iter_mut().zip(&items) {
            *widget = ui.scope_id().with(("row", item.id));
            table.row(ui, (item.id, &item.progress()), &view);
        }
    });
    let delay = output.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
    output.drop_without_applying_deltas();
    (
        delay,
        widgets.map(|id| egui::Tooltip::was_tooltip_open_last_frame(ctx, id)),
    )
}

#[test]
fn moving_across_rows_schedules_one_delayed_tooltip() {
    let ctx = egui::Context::default();
    crate::theme::install(&ctx);
    let mut table = Table::default();
    let mut frame =
        |ms, row| hover_frame(&ctx, &mut table, hover_input(ms, row));
    let none = [false; 3];
    for (ms, row) in [(0, 0.5), (10, 1.5), (20, 2.5)] {
        assert_eq!(frame(ms, Some(row)).1, none);
    }
    // Input gets a follow-up pass. Velocity remains nonzero after that,
    // but tooltip timing must not keep requesting immediate frames.
    for ms in (25..=50).step_by(5) {
        let (delay, open) = frame(ms, None);
        assert_eq!(open, none);
        assert!(ctx.input(|i| i.pointer.is_moving()));
        if ms >= 35 {
            assert!(
                delay > Duration::ZERO && delay <= Duration::from_millis(500)
            );
        }
    }
    assert_eq!(frame(490, None).1, none);
    frame(570, None);
    assert_eq!(frame(575, None).1, [false, false, true]);
    frame(580, Some(4.5));
    assert_eq!(frame(585, None).1, none);
}
