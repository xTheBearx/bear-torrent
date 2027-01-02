//! Apply discrete wheel notches without animating the download list.

use eframe::egui::{self, Event, MouseWheelSource, MouseWheelUnit, TouchPhase};

#[cfg(test)]
mod tests;

// Leave the event in place for tooltip timing. Only take the distance of
// an ordinary vertical notch. Precise gestures, zoom and other axes keep
// the toolkit's original event and smoothing.
pub(super) fn take_lines(input: &mut egui::RawInput) -> f32 {
    let mut lines = 0.;
    for event in &mut input.events {
        if let Event::MouseWheel {
            unit: MouseWheelUnit::Line,
            phase: TouchPhase::Move,
            source: MouseWheelSource::Wheel | MouseWheelSource::Unknown,
            delta,
            modifiers,
        } = event
        {
            if modifiers.is_none() && delta.x == 0. && delta.y.fract() == 0. {
                lines += std::mem::take(&mut delta.y);
            }
        }
    }
    lines
}

pub(super) fn apply(ctx: &egui::Context, lines: &mut f32) {
    if *lines != 0. {
        let speed = ctx.options(|o| o.input_options.line_scroll_speed);
        let points = std::mem::take(lines) * speed;
        ctx.input_mut(|i| i.smooth_scroll_delta.y += points);
    }
}
