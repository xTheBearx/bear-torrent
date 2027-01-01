//! Text entry, checkboxes and selectors.

use super::{focus_line, line, menu_row, width_of, words};
use crate::theme::{
    colors, BODY, FIELD, INDICATOR, LIST_ROW, MARK_LINE, MENU_ROW, SLIDE,
};
use eframe::egui::{
    self, EventFilter, FontId, Frame, Key, Margin, Rect, Response, Role, Sense,
    Stroke, StrokeKind, Ui, WidgetInfo,
};

/// One line of text.
pub fn field(ui: &mut Ui, edit: egui::TextEdit<'_>, id: egui::Id) -> Response {
    let p = colors(ui);
    let focused = ui.memory(|m| m.has_focus(id));
    let frame = Frame::new()
        .fill(p.panel)
        .stroke(line(if focused { p.accent } else { p.border }))
        .inner_margin(Margin::same(3));
    ui.add(edit.id(id).frame(frame).min_size(egui::vec2(0., FIELD)))
}

fn draw_mark(ui: &Ui, square: Rect, on: Option<bool>, hovered: bool) {
    let p = colors(ui);
    let painter = ui.painter();
    let at = |x: f32, y: f32| square.min + egui::vec2(x, y);
    let white = Stroke::new(1.6, p.on_accent);
    match on {
        Some(false) => {
            let edge = if hovered { p.accent } else { p.divider };
            painter.rect(square, 2., p.panel, line(edge), StrokeKind::Inside);
        }
        Some(true) => {
            painter.rect_filled(square, 2., p.accent);
            painter.line(vec![at(3., 7.2), at(5.8, 10.), at(11., 4.3)], white);
        }
        None => {
            painter.rect_filled(square, 2., p.accent);
            painter.line_segment([at(3.5, 7.), at(10.5, 7.)], white);
        }
    }
}

fn focus_mark(ui: &Ui, square: Rect) {
    let stroke = Stroke::new(MARK_LINE, colors(ui).accent);
    ui.painter()
        .rect_stroke(square.expand(3.), 3., stroke, StrokeKind::Inside);
}

/// A box to tick. `None` shows that it is ticked partly.
pub fn tick(ui: &mut Ui, on: Option<bool>, text: &str, name: &str) -> Response {
    let p = colors(ui);
    let wide = if text.is_empty() {
        INDICATOR
    } else {
        INDICATOR + 6. + width_of(ui, text)
    };
    let size = egui::vec2(wide, LIST_ROW);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let middle = egui::pos2(rect.left() + INDICATOR / 2., rect.center().y);
    let square = Rect::from_center_size(middle, egui::Vec2::splat(INDICATOR));
    draw_mark(ui, square, on, response.hovered());
    if !text.is_empty() {
        let rest = rect.with_min_x(rect.left() + INDICATOR + 6.);
        words(ui, rest.expand2(egui::vec2(1., 0.)), text.into(), p.text);
    }
    if response.has_focus() {
        focus_mark(ui, square);
    }
    response.widget_info(|| {
        WidgetInfo::selected(
            Role::CheckBox,
            ui.is_enabled(),
            on == Some(true),
            name,
        )
    });
    response
}

fn segments(rect: Rect, widths: Vec<f32>) -> Vec<Rect> {
    let mut parts = Vec::new();
    let mut left = rect.left() + 2.;
    for width in widths {
        let x = left..=left + width;
        parts.push(Rect::from_x_y_ranges(
            x,
            rect.top() + 2.0..=rect.bottom() - 2.,
        ));
        left += width;
    }
    parts
}

fn picked(ui: &Ui, group: &Response, parts: &[Rect], mut at: usize) -> usize {
    let id = group.id;
    if group.has_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
        group.surrender_focus(); // Enter is for the OK button.
    }
    if group.clicked() {
        let pointer = group.interact_pointer_pos();
        let hit =
            pointer.and_then(|pos| parts.iter().position(|r| r.contains(pos)));
        at = hit.unwrap_or(at);
    }
    if group.has_focus() {
        ui.memory_mut(|m| m.set_focus_lock_filter(id, ARROWS));
        ui.input(|i| {
            if i.key_pressed(Key::ArrowRight) || i.key_pressed(Key::ArrowDown) {
                at = (at + 1).min(parts.len() - 1);
            }
            if i.key_pressed(Key::ArrowLeft) || i.key_pressed(Key::ArrowUp) {
                at = at.saturating_sub(1);
            }
        });
    }
    at
}

/// Only a fresh choice slides, and not when the system asks for less motion.
fn slide_time(since: Option<f64>, less: bool) -> f32 {
    match since {
        Some(since) if since < 0.5 && !less => SLIDE,
        _ => 0.,
    }
}

/// Where the pill is between `from` and `to`, fast at first and slowing down.
fn eased(from: f32, to: f32, part: f32) -> f32 {
    let left = 1. - part.clamp(0., 1.);
    to + (from - to) * left * left * left
}

/// The pill's ends now, on the way from where the last choice found it.
fn pill_ends(ui: &Ui, id: egui::Id, part: Rect) -> (f32, f32) {
    let now = ui.input(|i| i.time);
    let chosen = ui.data(|d| d.get_temp::<(f64, f32, f32)>(id));
    let time = slide_time(chosen.map(|c| now - c.0), crate::motion::less());
    let Some((since, left, right)) = chosen.filter(|_| time > 0.) else {
        return (part.left(), part.right());
    };
    let done = ((now - since) as f32 / time).min(1.);
    if done < 1. {
        ui.ctx().request_repaint();
    }
    (
        eased(left, part.left(), done),
        eased(right, part.right(), done),
    )
}

fn paint_track(ui: &Ui, group: &Response, part: Rect) {
    let p = colors(ui);
    let rect = group.rect;
    let (x0, x1) = pill_ends(ui, group.id, part);
    let painter = ui.painter();
    painter.rect(rect, 3., p.window, line(p.border), StrokeKind::Inside);
    let pill = Rect::from_x_y_ranges(x0..=x1, part.y_range());
    painter.rect(pill, 2., p.chosen_bg, line(p.chosen), StrokeKind::Inside);
}

fn paint_options<'a>(
    ui: &mut Ui,
    group: &Response,
    at: usize,
    choices: impl Iterator<Item = (&'a str, Rect)>,
) {
    let id = group.id;
    let p = colors(ui);
    let painter = ui.painter();
    for (i, (text, part)) in choices.enumerate() {
        let color = if i == at { p.on_chosen } else { p.text };
        let font = FontId::proportional(BODY);
        painter.text(
            part.center(),
            egui::Align2::CENTER_CENTER,
            text,
            font,
            color,
        );
        // One name for each, for screen readers.
        let part = ui.interact(part, id.with(i), Sense::hover());
        part.widget_info(|| {
            WidgetInfo::selected(Role::RadioButton, true, i == at, text)
        });
    }
    focus_line(ui, group);
}

/// One of a few: a track with an orange pill on the chosen one. The arrows
/// choose too.
pub fn options<T: Copy + PartialEq>(
    ui: &mut Ui,
    id: &str,
    value: &mut T,
    all: &[(T, &str)],
) {
    if all.is_empty() {
        return;
    }
    let widths: Vec<_> =
        all.iter().map(|(_, t)| width_of(ui, t) + 24.).collect();
    let size = egui::vec2(widths.iter().sum::<f32>() + 4., FIELD);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let id = ui.scope_id().with(id);
    let group = ui.interact(rect, id, Sense::click());
    let before = all.iter().position(|(v, _)| v == value).unwrap_or(0);
    let parts = segments(rect, widths);
    let at = picked(ui, &group, &parts, before);
    // Only the user's choice slides.
    let now = ui.input(|i| i.time);
    if at != before {
        *value = all[at].0;
        let from = (now, parts[before].left(), parts[before].right());
        ui.data_mut(|d| d.insert_temp(id, from));
    }
    paint_track(ui, &group, parts[at]);
    let choices = all.iter().map(|&(_, text)| text).zip(parts);
    paint_options(ui, &group, at, choices);
}

const ARROWS: EventFilter = EventFilter {
    tab: false,
    horizontal_arrows: true,
    vertical_arrows: true,
    escape: false,
};

fn list_style(ui: &mut Ui) {
    let p = colors(ui);
    ui.spacing_mut().interact_size.y = FIELD;
    let w = &mut ui.visuals_mut().widgets;
    for state in [&mut w.inactive, &mut w.hovered, &mut w.open, &mut w.active] {
        state.corner_radius = egui::CornerRadius::ZERO;
        state.weak_bg_fill = p.panel;
    }
    w.inactive.bg_stroke = line(p.border);
    w.open.bg_stroke = line(p.accent);
}

fn combo(label: &Response, width: f32, name: String) -> egui::ComboBox<'_> {
    egui::ComboBox::from_id_salt(label.id)
        .selected_text(name)
        .truncate()
        .width(width)
        .height(20. * MENU_ROW)
        .icon(|ui, rect, _, _| {
            let color = colors(ui).text;
            let font = FontId::proportional(BODY);
            let middle = egui::Align2::CENTER_CENTER;
            ui.painter().text(rect.center(), middle, "▾", font, color);
        })
}

fn choose<T: PartialEq>(
    ui: &Ui,
    value: &T,
    all: &[T],
    name: impl Fn(&T) -> String,
) -> Option<usize> {
    let at = all.iter().position(|o| o == value).unwrap_or(0);
    ui.input(|i| {
        let typed = i.events.iter().find_map(|e| match e {
            egui::Event::Text(t) if !t.trim().is_empty() => {
                Some(t.to_lowercase())
            }
            _ => None,
        });
        let starts = |t: String| {
            let mut names = all.iter().map(|o| name(o).to_lowercase());
            names.position(|n| n.starts_with(&t))
        };
        if i.key_pressed(Key::ArrowDown) {
            Some((at + 1).min(all.len() - 1))
        } else if i.key_pressed(Key::ArrowUp) {
            Some(at.saturating_sub(1))
        } else {
            typed.and_then(starts)
        }
    })
}

fn list_rows<T: Clone + PartialEq>(
    ui: &mut Ui,
    value: &mut T,
    all: &[T],
    name: &impl Fn(&T) -> String,
) {
    for option in all {
        if menu_row(ui, option == value, [&name(option), ""]) {
            *value = option.clone();
        }
    }
}

/// A list that drops down, for five or more options.
pub fn drop_down<T: Clone + PartialEq>(
    ui: &mut Ui,
    (label, width): (&Response, f32),
    value: &mut T,
    (all, name): (&[T], impl Fn(&T) -> String),
) {
    if all.is_empty() {
        return;
    }
    let shown = ui.scope(|ui| {
        list_style(ui);
        combo(label, width, name(value))
            .show_ui(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.;
                ui.set_width(width - 8.);
                list_rows(ui, value, all, &name);
            })
            .response
            .labelled_by(label.id)
    });
    let list = shown.inner;
    // While the popup is open, the arrows navigate entries instead.
    if list.has_focus() && !egui::Popup::is_any_open(ui.ctx()) {
        ui.memory_mut(|m| m.set_focus_lock_filter(list.id, ARROWS));
        if let Some(to) = choose(ui, value, all, name) {
            *value = all[to].clone();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pill_slows_down() {
        let at = |part| eased(0., 100., part);
        assert_eq!((at(0.), at(1.)), (0., 100.));
        assert!(at(0.5) > 80.);
    }

    #[test]
    fn the_pill_slides_only_after_a_choice_and_if_motion_is_wanted() {
        assert_eq!(slide_time(Some(0.1), false), SLIDE);
        for (since, less) in [(Some(0.1), true), (Some(1.), false)] {
            assert_eq!(slide_time(since, less), 0.);
        }
        assert_eq!(slide_time(None, false), 0.);
    }
}
