//! The controls that every page is made of.

use crate::theme::*;
use eframe::egui::{
    self, Color32, EventFilter, FontId, Frame, Key, Margin, Rect, Response, RichText, Role, Sense,
    Stroke, StrokeKind, Ui, WidgetInfo,
};

fn line(color: Color32) -> Stroke {
    Stroke::new(LINE, color)
}

fn width_of(ui: &Ui, text: &str) -> f32 {
    let font = FontId::proportional(BODY);
    let galley = ui
        .painter()
        .layout_no_wrap(text.into(), font, Color32::WHITE);
    galley.size().x
}

/// Words in the middle of the height, cut short with … when they do not fit.
fn words(ui: &Ui, rect: Rect, text: RichText, color: Color32) {
    let galley = egui::WidgetText::from(text.color(color)).into_galley(
        ui,
        Some(egui::TextWrapMode::Truncate),
        rect.width(),
        egui::TextStyle::Body,
    );
    let y = rect.center().y - galley.size().y / 2.;
    ui.painter()
        .galley(egui::pos2(rect.left(), y), galley, color);
}

/// The line around what has the keyboard.
fn focus_line(ui: &Ui, response: &Response) {
    if response.has_focus() {
        let stroke = Stroke::new(MARK_LINE, colors(ui).accent);
        ui.painter()
            .rect_stroke(response.rect, 2., stroke, StrokeKind::Inside);
    }
}

// Buttons

/// The one button in a bar that goes on with the work.
pub fn main_button(ui: &mut Ui, enabled: bool, text: &str) -> Response {
    let accent = colors(ui).accent;
    ui.scope(|ui| {
        let w = &mut ui.visuals_mut().widgets;
        for state in [&mut w.inactive, &mut w.hovered, &mut w.active] {
            state.fg_stroke.color = accent;
            state.bg_stroke.color = accent;
        }
        ui.add_enabled(enabled, egui::Button::new(text))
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
        ui.add_enabled(enabled, egui::Button::new(text.into()))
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

pub fn work_button(ui: &mut Ui, work: &mut Work, enabled: bool, words: [&str; 4]) -> bool {
    let [idle, running, done, failed] = words;
    let p = colors(ui);
    let now = ui.input(|i| i.time);
    let filled = |ui: &mut Ui, text: String, color: Color32| {
        ui.scope(|ui| {
            let w = &mut ui.visuals_mut().widgets;
            for state in [&mut w.inactive, &mut w.hovered] {
                state.weak_bg_fill = color;
                state.bg_stroke = line(color);
            }
            let _ = ui.button(RichText::new(text).color(p.on_state));
        });
    };
    match *work {
        Work::Running => {
            ui.ctx().request_repaint_after_secs(0.11);
            // The half circle turns.
            let turn = ["◐", "◓", "◑", "◒"][(now / 0.11) as usize % 4];
            ui.add_enabled(false, egui::Button::new(format!("{turn} {running}")));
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
            return ui.add_enabled(enabled, egui::Button::new(idle)).clicked();
        }
    }
    false
}

/// The buttons of a dialog, at the right. Returns the one that was clicked.
pub fn dialog_buttons(ui: &mut Ui, buttons: &[(&str, bool)]) -> Option<usize> {
    let mut clicked = None;
    ui.horizontal(|ui| {
        let gaps = GAP * (buttons.len() - 1) as f32;
        let widths = buttons.iter().map(|(text, _)| width_of(ui, text) + 20.);
        let all = widths.sum::<f32>() + gaps;
        ui.add_space((ui.available_width() - all).max(0.));
        for (i, (text, enabled)) in buttons.iter().enumerate() {
            if ui.add_enabled(*enabled, egui::Button::new(*text)).clicked() {
                clicked = Some(i);
            }
        }
    });
    clicked
}

// Fields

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
        WidgetInfo::selected(Role::CheckBox, ui.is_enabled(), on == Some(true), name)
    });
    response
}

/// One of a few: a track with an orange pill on the chosen one. The arrows choose too.
pub fn options<T: Copy + PartialEq>(ui: &mut Ui, id: &str, value: &mut T, all: &[(T, &str)]) {
    let p = colors(ui);
    let widths: Vec<_> = all.iter().map(|(_, t)| width_of(ui, t) + 24.).collect();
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
        let hit = pointer.and_then(|pos| parts.iter().position(|r| r.contains(pos)));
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
    let slide = |name, to| ui.ctx().animate_value_with_time(id.with(name), to, time);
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
        part.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, i == at, *text));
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
    let p = colors(ui);
    let shown = ui.scope(|ui| {
        ui.spacing_mut().interact_size.y = FIELD;
        let w = &mut ui.visuals_mut().widgets;
        for state in [&mut w.inactive, &mut w.hovered, &mut w.open, &mut w.active] {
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
                    egui::Event::Text(t) if !t.trim().is_empty() => Some(t.to_lowercase()),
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

// Menus

/// One command in a menu. Returns true, and closes the menu, when it is chosen.
pub fn menu_row(ui: &mut Ui, enabled: bool, on: bool, text: &str, keys: &str) -> bool {
    let p = colors(ui);
    let size = egui::vec2(ui.available_width(), MENU_ROW);
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(size, sense);
    let here = enabled && (response.hovered() || response.has_focus());
    let (color, weak) = if here {
        ui.painter().rect_filled(rect, 0., p.selection);
        (p.on_selection, p.on_selection)
    } else if enabled {
        (p.text, p.muted)
    } else {
        (p.disabled, p.disabled)
    };
    if on {
        let mark = Rect::from_min_size(rect.min + egui::vec2(6., 0.), egui::vec2(18., MENU_ROW));
        words(ui, mark, "✓".into(), color);
    }
    let end = rect.right() - 8.;
    let keys_at = end - width_of(ui, keys);
    let inner = rect.with_min_x(rect.left() + 24.);
    words(ui, inner.with_max_x(keys_at - 4.), text.into(), color);
    words(
        ui,
        Rect::from_x_y_ranges(keys_at - 1.0..=end + 2., rect.y_range()),
        keys.into(),
        weak,
    );
    response.widget_info(|| WidgetInfo::selected(Role::MenuItem, enabled, on, text));
    let chosen = enabled && response.clicked();
    if chosen {
        ui.close();
    }
    chosen
}

pub fn menu_line(ui: &mut Ui) {
    let size = egui::vec2(ui.available_width(), 7.);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let x = rect.left() + 6.0..=rect.right() - 6.;
    ui.painter()
        .hline(x, rect.center().y, line(colors(ui).border));
}

/// Set up the inside of a menu.
pub fn menu_body(ui: &mut Ui, width: f32) {
    ui.spacing_mut().item_spacing.y = 0.;
    ui.set_width(width);
}

/// A menu in the bar at the top.
pub fn menu(ui: &mut Ui, name: &str, add: impl FnOnce(&mut Ui)) {
    ui.menu_button(name, |ui| {
        menu_body(ui, 250.);
        add(ui);
    });
}

// Bars

pub fn bar(fill: Color32) -> Frame {
    Frame::new()
        .fill(fill)
        .inner_margin(Margin::symmetric(8, 0))
}

/// Drawn on a grid of 16.
#[derive(Clone, Copy, PartialEq)]
pub enum Icon {
    Downloads,
    Add,
    Back,
}

fn draw(ui: &Ui, icon: Icon, rect: Rect, color: Color32) {
    let unit = rect.width() / 16.;
    let at = |x: f32, y: f32| rect.min + egui::vec2(x, y) * unit;
    let stroke = Stroke::new(1.3 * unit, color);
    let lines: &[&[(f32, f32)]] = match icon {
        Icon::Downloads => &[
            &[(8., 2.), (8., 10.)],
            &[(4.5, 6.8), (8., 10.3), (11.5, 6.8)],
            &[(2., 10.5), (2., 14.), (14., 14.), (14., 10.5)],
        ],
        Icon::Add => &[&[(8., 2.5), (8., 13.5)], &[(2.5, 8.), (13.5, 8.)]],
        Icon::Back => &[&[(14., 8.), (2.5, 8.)], &[(7., 3.5), (2.5, 8.), (7., 12.5)]],
    };
    for points in lines {
        let points: Vec<_> = points.iter().map(|(x, y)| at(*x, *y)).collect();
        // Round ends.
        for end in [points[0], points[points.len() - 1]] {
            ui.painter().circle_filled(end, stroke.width / 2., color);
        }
        ui.painter().line(points, stroke);
    }
}

/// One of the kinds of work, with the line under the one that is shown.
pub fn view(ui: &mut Ui, icon: Icon, text: &str, current: bool) -> Response {
    let p = colors(ui);
    let font = FontId::new(VIEW_NAME, semibold());
    let name = ui
        .painter()
        .layout_no_wrap(text.into(), font, Color32::PLACEHOLDER);
    let size = egui::vec2(name.size().x + 18. + 6. + 24., ui.available_height());
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let color = if current || response.hovered() {
        p.text
    } else {
        p.muted
    };
    let left = egui::pos2(rect.left() + 12., rect.center().y - 9.);
    let square = Rect::from_min_size(left, egui::Vec2::splat(18.));
    draw(ui, icon, square, color);
    let at = egui::pos2(square.right() + 6., rect.center().y - name.size().y / 2.);
    ui.painter().galley(at, name, color);
    if current {
        let mark = rect.with_min_y(rect.bottom() - MARK_LINE);
        ui.painter().rect_filled(mark, 0., p.accent);
    }
    response.widget_info(|| WidgetInfo::selected(Role::Tab, true, current, text));
    focus_line(ui, &response);
    response
}

/// A button that is only an icon. `about` says what it does, with its keys.
pub fn icon_button(ui: &mut Ui, enabled: bool, icon: Icon, about: &str) -> Response {
    let p = colors(ui);
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(egui::Vec2::splat(BAR_BUTTON), sense);
    if enabled && response.hovered() {
        let edge = line(p.button_border);
        ui.painter()
            .rect(rect, 2., p.hover, edge, StrokeKind::Inside);
    }
    let square = Rect::from_center_size(rect.center(), egui::Vec2::splat(INDICATOR));
    draw(ui, icon, square, if enabled { p.text } else { p.disabled });
    focus_line(ui, &response);
    response.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, about));
    response.on_hover_text(about)
}

/// A small fact in the status bar that can be changed. A line stands before it.
pub fn fact(ui: &mut Ui, text: RichText) -> Response {
    let button = tool(ui, true, text);
    ui.separator();
    button
}

/// A filled box: something needs attention, and a click leads to it.
pub fn alarm(ui: &mut Ui, text: &str, fill: Color32) -> Response {
    let p = colors(ui);
    ui.scope(|ui| {
        let w = &mut ui.visuals_mut().widgets;
        for state in [&mut w.inactive, &mut w.hovered, &mut w.active] {
            state.weak_bg_fill = fill;
            state.bg_stroke.color = fill;
        }
        w.active.bg_stroke.color = p.accent;
        ui.button(RichText::new(text).color(p.on_state))
    })
    .inner
}

// What stands on a page

/// The title of a group: small spaced capitals.
pub fn heading(ui: &mut Ui, text: &str) {
    let text = RichText::new(text.to_uppercase()).size(SMALL);
    ui.label(text.extra_letter_spacing(1.).color(colors(ui).muted));
}

#[derive(Clone, Copy, PartialEq)]
pub enum Tone {
    Warning,
    Danger,
}

/// Something that needs attention, and at the right what puts it right.
pub fn note(ui: &mut Ui, tone: Tone, text: &str, button: Option<&str>) -> bool {
    let p = colors(ui);
    let (fill, edge, color, sign) = match tone {
        Tone::Warning => (p.chosen_bg, p.chosen, p.on_chosen, "⚠"),
        Tone::Danger => (p.panel, p.fail, p.fail, "✕"),
    };
    let all = ui.available_width();
    let wide = button.map_or(0., |b| width_of(ui, b) + 20.);
    let gap = if button.is_some() { GAP_GROUP } else { 0. };
    let words = egui::WidgetText::from(RichText::new(text).color(color)).into_galley(
        ui,
        Some(egui::TextWrapMode::Wrap),
        (all - 20. - 18. - gap - wide).max(80.),
        egui::TextStyle::Body,
    );
    let inside = words
        .size()
        .y
        .max(if button.is_some() { LIST_ROW } else { 0. });
    let size = egui::vec2(all, inside + 14.);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(Role::Label, true, text));
    let edge = line(edge);
    ui.painter().rect(rect, 0., fill, edge, StrokeKind::Inside);
    let top = rect.center().y - words.size().y / 2.;
    let left = rect.left() + 10.;
    let font = FontId::proportional(BODY);
    let start = egui::Align2::LEFT_TOP;
    ui.painter()
        .text(egui::pos2(left, top), start, sign, font, color);
    ui.painter()
        .galley(egui::pos2(left + 18., top), words, color);
    button.is_some_and(|button| {
        let at = egui::pos2(rect.right() - 10. - wide, rect.center().y - LIST_ROW / 2.);
        let place = Rect::from_min_size(at, egui::vec2(wide, LIST_ROW));
        // `ui.put` would move what follows up beside the button.
        let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(place));
        inside.button(button).clicked()
    })
}

/// The user moves with the keyboard, so show where it is.
pub fn by_keyboard(ui: &Ui) -> bool {
    let id = egui::Id::unique("by keyboard");
    let before = ui.data(|d| d.get_temp(id)).unwrap_or(false);
    let last = ui.input(|i| {
        i.events.iter().rev().find_map(|e| match e {
            egui::Event::Key { pressed: true, .. } => Some(true),
            egui::Event::PointerButton { pressed: true, .. } => Some(false),
            _ => None,
        })
    });
    let now = last.unwrap_or(before);
    if now != before {
        ui.data_mut(|d| d.insert_temp(id, now));
    }
    now
}

/// One figure at a glance, with the color of its state at the left edge.
pub fn card(ui: &mut Ui, width: f32, color: Color32, title: &str, figure: &str, detail: &str) {
    let p = colors(ui);
    let size = egui::vec2(width, CARD_HEIGHT);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter();
    painter.rect(rect, 4., p.panel, line(p.border), StrokeKind::Inside);
    let edge = rect.with_max_x(rect.left() + CARD_EDGE);
    let round = egui::CornerRadius {
        nw: 4,
        sw: 4,
        ..Default::default()
    };
    painter.rect_filled(edge, round, color);
    let inner = rect.shrink2(egui::vec2(14., 6.));
    let row = |top: f32, height: f32| {
        let top = inner.top() + top;
        Rect::from_x_y_ranges(inner.x_range(), top..=top + height)
    };
    let title_text = RichText::new(title.to_uppercase()).size(SMALL);
    words(
        ui,
        row(0., 15.),
        title_text.extra_letter_spacing(1.),
        p.muted,
    );
    words(ui, row(15., 25.), bold(figure, FIGURE), color);
    words(ui, row(41., 16.), detail.into(), p.text);
    response.widget_info(|| {
        let text = format!("{title}: {figure}, {detail}");
        WidgetInfo::labeled(Role::Label, true, text)
    });
}

/// How far something is, as a bar in `rect`.
pub fn progress(ui: &Ui, rect: Rect, part: f32, fill: Color32) {
    let p = colors(ui);
    let part = if part.is_finite() {
        part.clamp(0., 1.)
    } else {
        0.
    };
    ui.painter().rect_filled(rect, 2., p.border);
    let done = rect.with_max_x(rect.left() + rect.width() * part);
    ui.painter().rect_filled(done, 2., fill);
}

// Dialogs

/// A question or a set of choices over the window. Returns false when Esc or a click
/// beside it closes it.
pub fn dialog(ctx: &egui::Context, id: &str, width: f32, add: impl FnOnce(&mut Ui)) -> bool {
    let style = ctx.global_style();
    let frame = Frame::new()
        .fill(style.visuals.panel_fill)
        .stroke(style.visuals.window_stroke)
        .inner_margin(DIALOG_MARGIN);
    let modal = egui::Modal::new(egui::Id::unique(id))
        .frame(frame)
        .backdrop_color(Color32::from_black_alpha(160));
    let shown = modal.show(ctx, |ui| {
        ui.set_width(width.min(ctx.content_rect().width() - 40.));
        add(ui);
    });
    !shown.should_close()
}

/// Enter was pressed, and no button would take it.
pub fn enter(ui: &Ui, field: Option<egui::Id>) -> bool {
    let focus = ui.memory(|m| m.focused());
    (focus.is_none() || focus == field) && ui.input(|i| i.key_pressed(Key::Enter))
}

// Tables

/// The columns of a table: the first takes what the others leave.
pub struct Columns(pub Vec<Rect>);

impl Columns {
    pub fn new(row: Rect, widths: &[f32]) -> Self {
        let mut right = row.right();
        let mut all = Vec::new();
        for width in widths.iter().rev() {
            all.push(Rect::from_x_y_ranges(right - width..=right, row.y_range()));
            right -= width;
        }
        all.push(row.with_max_x(right));
        all.reverse();
        Self(all)
    }

    pub fn text(&self, ui: &Ui, column: usize, text: RichText, color: Color32) {
        words(ui, self.0[column].shrink2(egui::vec2(8., 0.)), text, color);
    }
}

pub fn table_title(ui: &Ui, rect: Rect, text: &str) {
    let title = RichText::new(text).size(SMALL).extra_letter_spacing(1.);
    let inner = rect.shrink2(egui::vec2(8., 0.));
    words(ui, inner, title, colors(ui).muted);
}
