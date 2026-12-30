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
        .inner_margin(Margin::symmetric(5, 3));
    ui.add(edit.id(id).frame(frame).min_size(egui::vec2(0., FIELD)))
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
    let painter = ui.painter();
    let at = |x: f32, y: f32| square.min + egui::vec2(x, y);
    let white = Stroke::new(1.6, p.on_accent);
    match on {
        Some(false) => {
            let edge = if response.hovered() {
                p.accent
            } else {
                p.divider
            };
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
    if !text.is_empty() {
        let rest = rect.with_min_x(rect.left() + INDICATOR + 6.);
        words(ui, rest.expand2(egui::vec2(1., 0.)), text.into(), p.text);
    }
    if response.has_focus() {
        let stroke = Stroke::new(MARK_LINE, p.accent);
        painter.rect_stroke(square.expand(3.), 3., stroke, StrokeKind::Inside);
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
    let p = colors(ui);
    let widths: Vec<_> =
        all.iter().map(|(_, t)| width_of(ui, t) + 24.).collect();
    let size = egui::vec2(widths.iter().sum::<f32>() + 4., FIELD);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let id = ui.scope_id().with(id);
    let group = ui.interact(rect, id, Sense::click());
    if group.has_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
        group.surrender_focus(); // Enter is for the OK button.
    }
    let mut at = all.iter().position(|(v, _)| v == value).unwrap_or(0);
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
    let before = at;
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
                at = (at + 1).min(all.len() - 1);
            }
            if i.key_pressed(Key::ArrowLeft) || i.key_pressed(Key::ArrowUp) {
                at = at.saturating_sub(1);
            }
        });
    }
    // Only the user's choice slides.
    let now = ui.input(|i| i.time);
    if at != before {
        *value = all[at].0;
        ui.data_mut(|d| d.insert_temp(id, now));
    }
    let chosen = ui.data(|d| d.get_temp::<f64>(id));
    let time = match chosen {
        Some(t) if now - t < 0.5 => SLIDE,
        _ => 0.,
    };
    let slide =
        |name, to| ui.ctx().animate_value_with_time(id.with(name), to, time);
    let (x0, x1) = (
        slide("left", parts[at].left()),
        slide("right", parts[at].right()),
    );
    let painter = ui.painter();
    painter.rect(rect, 3., p.window, line(p.border), StrokeKind::Inside);
    let pill = Rect::from_x_y_ranges(x0..=x1, parts[at].y_range());
    painter.rect(pill, 2., p.chosen_bg, line(p.chosen), StrokeKind::Inside);
    for (i, ((_, text), part)) in all.iter().zip(&parts).enumerate() {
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
        let part = ui.interact(*part, id.with(i), Sense::hover());
        part.widget_info(|| {
            WidgetInfo::selected(Role::RadioButton, true, i == at, *text)
        });
    }
    focus_line(ui, &group);
}

const ARROWS: EventFilter = EventFilter {
    tab: false,
    horizontal_arrows: true,
    vertical_arrows: true,
    escape: false,
};

/// A list that drops down, for five or more options.
pub fn drop_down<T: Clone + PartialEq>(
    ui: &mut Ui,
    label: &Response,
    width: f32,
    value: &mut T,
    all: &[T],
    name: impl Fn(&T) -> String,
) {
    if all.is_empty() {
        return;
    }
    let p = colors(ui);
    let shown = ui.scope(|ui| {
        ui.spacing_mut().interact_size.y = FIELD;
        let w = &mut ui.visuals_mut().widgets;
        for state in
            [&mut w.inactive, &mut w.hovered, &mut w.open, &mut w.active]
        {
            state.corner_radius = egui::CornerRadius::ZERO;
            state.weak_bg_fill = p.panel;
        }
        w.inactive.bg_stroke = line(p.border);
        w.open.bg_stroke = line(p.accent);
        egui::ComboBox::from_id_salt(label.id)
            .selected_text(name(value))
            .truncate()
            .width(width)
            .height(20. * MENU_ROW)
            .icon(|ui, rect, _, _| {
                let color = colors(ui).text;
                let font = FontId::proportional(BODY);
                let middle = egui::Align2::CENTER_CENTER;
                ui.painter().text(rect.center(), middle, "▾", font, color);
            })
            .show_ui(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.;
                ui.set_width(width - 8.);
                for option in all {
                    if menu_row(ui, true, option == value, &name(option), "") {
                        *value = option.clone();
                    }
                }
            })
            .response
            .labelled_by(label.id)
    });
    let list = shown.inner;
    if list.has_focus() {
        // While it is open the arrows move through its entries.
        if !egui::Popup::is_any_open(ui.ctx()) {
            ui.memory_mut(|m| m.set_focus_lock_filter(list.id, ARROWS));
            let at = all.iter().position(|o| o == value).unwrap_or(0);
            let to = ui.input(|i| {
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
            });
            if let Some(to) = to {
                *value = all[to].clone();
            }
        }
    }
}
