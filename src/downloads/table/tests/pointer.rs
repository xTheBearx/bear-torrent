//! Check which row lights up and owns the remove button after movement.

use super::*;
use egui::{pos2, Context, FullOutput, Shape};

const WIDTH: f32 = 420.;

fn frame(
    ctx: &Context,
    table: &mut Table,
    events: impl IntoIterator<Item = Event>,
) -> (FullOutput, Option<Ask>) {
    let items = [named_item(2, "First"), named_item(6, "Second")];
    let view = RowContext {
        layout: Layout::new(WIDTH, &table.widths),
        ids: &[2, 6],
        items: &items,
    };
    let mut ask = None;
    let input = egui::RawInput {
        events: events.into_iter().collect(),
        ..Default::default()
    };
    let mut output = ctx.run_ui(input, |ui| {
        ui.set_width(WIDTH);
        ui.spacing_mut().item_spacing.y = 0.;
        for item in &items {
            let row = (item.id, &item.progress());
            ask = table.row(ui, row, &view).or(ask);
        }
    });
    output.textures_delta.clear();
    (output, ask)
}

fn remove_icons(frame: &FullOutput) -> Vec<usize> {
    frame
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            Shape::Text(t) if t.galley.text() == "✕" => {
                Some((t.pos.y / DOWNLOAD_ROW) as usize)
            }
            _ => None,
        })
        .collect()
}

#[test]
fn moving_within_a_row_keeps_its_paint_and_crossing_changes_it() {
    let ctx = Context::default();
    crate::theme::install(&ctx);
    let mut table = Table::default();
    frame(&ctx, &mut table, []);
    let mut hover = |x, row| {
        let at = pos2(x, row * DOWNLOAD_ROW);
        frame(&ctx, &mut table, [Event::PointerMoved(at)]).0
    };
    let first = hover(30., 0.5);
    assert_eq!(remove_icons(&first), [0]);
    assert_eq!(first.shapes, hover(40., 0.5).shapes);
    let next = hover(40., 1.5);
    assert_ne!(first.shapes, next.shapes);
    assert_eq!(remove_icons(&next), [1]);
    // egui keeps the interaction position for the rest of the exit pass.
    let exit = frame(&ctx, &mut table, [Event::PointerGone]).0;
    let delay = exit.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
    assert!(delay.is_zero());
    let gone = frame(&ctx, &mut table, []).0;
    assert!(remove_icons(&gone).is_empty());
    assert!(table.selected.is_empty());
}

#[test]
fn moving_directly_onto_a_hidden_remove_button_then_clicking() {
    let ctx = Context::default();
    crate::theme::install(&ctx);
    let mut table = Table::default();
    let over_second = Event::PointerMoved(pos2(30., 1.5 * DOWNLOAD_ROW));
    frame(&ctx, &mut table, []);
    let second = frame(&ctx, &mut table, [over_second]).0;
    assert_eq!(remove_icons(&second), [1]);
    let x = WIDTH - REMOVE / 2.;
    let [enter, press, release] = pointer_events(PointerButton::Primary, x);
    let first = frame(&ctx, &mut table, [enter]).0;
    assert_eq!(remove_icons(&first), [0]);
    // The button only joined the hit targets on the entry pass.
    let settled = frame(&ctx, &mut table, []).0;
    let at = pos2(x, DOWNLOAD_ROW / 2.);
    assert!(settled.shapes.iter().any(|s| {
        matches!(&s.shape, Shape::Rect(r)
            if r.rect.width() < REMOVE && r.rect.contains(at))
    }));
    assert_eq!(frame(&ctx, &mut table, [press]).1, None);
    assert_eq!(frame(&ctx, &mut table, [release]).1, Some(Ask::Remove));
    assert_eq!(table.selected, BTreeSet::from([2]));
}
