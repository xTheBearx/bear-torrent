//! Verify discrete wheel distances, gesture routing and redraw deadlines.

use super::{apply, take_lines};
use eframe::egui::{
    self, vec2, Event, Modifiers, MouseWheelSource as Source,
    MouseWheelUnit as Unit, RawInput, TouchPhase,
};
use std::time::Duration;

fn scroll(
    delta: [f32; 2],
    unit: Unit,
    source: Source,
    modifiers: Modifiers,
) -> Event {
    Event::MouseWheel {
        unit,
        delta: delta.into(),
        phase: TouchPhase::Move,
        source,
        modifiers,
    }
}

fn lines(amount: f32, source: Source) -> Event {
    scroll([0., amount], Unit::Line, source, Modifiers::NONE)
}

#[test]
fn notches_combine_once_at_the_configured_speed() {
    let mut raw = RawInput {
        events: vec![lines(-3., Source::Wheel), lines(1., Source::Unknown)],
        ..Default::default()
    };
    let mut saved = take_lines(&mut raw);
    assert_eq!(saved, -2.);
    let consumed = [lines(0., Source::Wheel), lines(0., Source::Unknown)];
    assert_eq!(raw.events, consumed);
    assert_eq!(take_lines(&mut raw), 0.);
    let ctx = egui::Context::default();
    ctx.options_mut(|o| o.input_options.line_scroll_speed = 27.);
    ctx.run_ui(raw, |ui| {
        ui.input_mut(|i| i.smooth_scroll_delta = vec2(3., 4.));
        apply(ui.ctx(), &mut saved);
        assert_eq!(saved, 0.);
        apply(ui.ctx(), &mut saved);
        assert_eq!(ui.input(|i| i.smooth_scroll_delta()), vec2(3., -50.));
    })
    .drop_without_applying_deltas();
}

#[test]
fn leave_gestures_and_modified_wheel_events_intact() {
    let plain = Modifiers::NONE;
    let wheel = Source::Wheel;
    let mut keep = vec![
        scroll([0., 1.], Unit::Line, wheel, Modifiers::CTRL),
        scroll([0., 1.], Unit::Line, wheel, Modifiers::SHIFT),
        scroll([1., 0.], Unit::Line, wheel, plain),
        scroll([1., 2.], Unit::Line, wheel, plain),
        scroll([0., 1.], Unit::Page, wheel, plain),
        scroll([0., 1.], Unit::Point, wheel, plain),
        lines(0.25, wheel),
        lines(-1.5, Source::Unknown),
        lines(-1., Source::Trackpad),
        lines(1., Source::Momentum),
        Event::PointerGone,
    ];
    for phase in [TouchPhase::Start, TouchPhase::End, TouchPhase::Cancel] {
        let mut event = lines(1., wheel);
        if let Event::MouseWheel { phase: p, .. } = &mut event {
            *p = phase;
        }
        keep.push(event);
    }
    let mut raw = RawInput {
        events: keep.clone(),
        ..Default::default()
    };
    assert_eq!(take_lines(&mut raw), 0.);
    assert_eq!(raw.events, keep);
}

fn frame(
    ctx: &egui::Context,
    tick: u32,
    events: Vec<Event>,
) -> (f32, Duration) {
    let mut input = RawInput {
        time: Some(f64::from(tick) * 0.005),
        events,
        ..Default::default()
    };
    let mut saved = take_lines(&mut input);
    let mut offset = 0.;
    let frame = ctx.run_ui(input, |ui| {
        apply(ui.ctx(), &mut saved);
        let area = egui::ScrollArea::vertical().max_height(160.);
        let list = area.show(ui, |ui| ui.set_min_size(vec2(400., 2000.)));
        offset = list.state.clamped_offset().y;
    });
    let delay = frame.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
    frame.drop_without_applying_deltas();
    (offset, delay)
}

#[test]
fn wheel_moves_the_list_in_one_step_without_continuous_frames() {
    let ctx = egui::Context::default();
    crate::theme::install(&ctx);
    ctx.options_mut(|o| o.input_options.line_scroll_speed = 32.);
    frame(&ctx, 0, vec![Event::PointerMoved(egui::pos2(30., 40.))]);
    for tick in 1..6 {
        frame(&ctx, tick, vec![]);
    }
    assert_eq!(frame(&ctx, 6, vec![lines(-2., Source::Wheel)]).0, 64.);
    for tick in 7..47 {
        let (offset, delay) = frame(&ctx, tick, vec![]);
        assert_eq!(offset, 64., "continued moving at tick {tick}");
        // Allow the follow-up pass egui schedules for input.
        if tick >= 10 {
            assert_eq!(delay, Duration::MAX, "still repainting at tick {tick}");
        }
    }
    assert_eq!(frame(&ctx, 47, vec![lines(1., Source::Unknown)]).0, 32.);
}
