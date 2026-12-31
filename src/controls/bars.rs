//! Toolbars, view switching and status bar actions.

use super::{focus_line, line, tool};
use crate::theme::{
    colors, semibold, BAR_BUTTON, INDICATOR, MARK_LINE, VIEW_NAME,
};
use eframe::egui::{
    self, Color32, FontId, Frame, Margin, Rect, Response, RichText, Role,
    Sense, Stroke, StrokeKind, Ui, WidgetInfo,
};

pub fn bar(fill: Color32) -> Frame {
    Frame::new()
        .fill(fill)
        .inner_margin(Margin::symmetric(8, 0))
}

/// The lines of an icon.
type Lines = &'static [&'static [(f32, f32)]];

const DOWNLOADS: Lines = &[
    &[(8., 2.), (8., 10.)],
    &[(4.5, 6.8), (8., 10.3), (11.5, 6.8)],
    &[(2., 10.5), (2., 14.), (14., 14.), (14., 10.5)],
];
const ADD: Lines = &[&[(8., 2.5), (8., 13.5)], &[(2.5, 8.), (13.5, 8.)]];
const BACK: Lines =
    &[&[(14., 8.), (2.5, 8.)], &[(7., 3.5), (2.5, 8.), (7., 12.5)]];
const FORWARD: Lines = &[
    &[(2., 8.), (13.5, 8.)],
    &[(9., 3.5), (13.5, 8.), (9., 12.5)],
];
/// A question mark.
const HELP: Lines = &[
    &[
        (5., 5.),
        (5.9, 3.),
        (8., 2.4),
        (10.2, 3.),
        (11., 4.9),
        (10.2, 6.8),
        (8., 8.4),
        (8., 10.4),
    ],
    &[(8., 13.4), (8., 13.6)],
];

/// Drawn on a grid of 16.
#[derive(Clone, Copy, PartialEq)]
pub enum Icon {
    Downloads,
    Add,
    Back,
    Forward,
    Help,
}

fn draw(ui: &Ui, icon: Icon, rect: Rect, color: Color32) {
    let unit = rect.width() / 16.;
    let at = |x: f32, y: f32| rect.min + egui::vec2(x, y) * unit;
    let stroke = Stroke::new(1.3 * unit, color);
    let lines = match icon {
        Icon::Downloads => DOWNLOADS,
        Icon::Add => ADD,
        Icon::Back => BACK,
        Icon::Forward => FORWARD,
        Icon::Help => HELP,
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
    let name =
        ui.painter()
            .layout_no_wrap(text.into(), font, Color32::PLACEHOLDER);
    let size =
        egui::vec2(name.size().x + 18. + 6. + 24., ui.available_height());
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let color = if current || response.hovered() {
        p.text
    } else {
        p.muted
    };
    let left = egui::pos2(rect.left() + 12., rect.center().y - 9.);
    let square = Rect::from_min_size(left, egui::Vec2::splat(18.));
    draw(ui, icon, square, color);
    let at =
        egui::pos2(square.right() + 6., rect.center().y - name.size().y / 2.);
    ui.painter().galley(at, name, color);
    if current {
        let mark = rect.with_min_y(rect.bottom() - MARK_LINE);
        ui.painter().rect_filled(mark, 0., p.accent);
    }
    response
        .widget_info(|| WidgetInfo::selected(Role::Tab, true, current, text));
    focus_line(ui, &response);
    response
}

/// A button that is only an icon. `about` says what it does, with its keys.
pub fn icon_button(
    ui: &mut Ui,
    enabled: bool,
    icon: Icon,
    about: &str,
) -> Response {
    let p = colors(ui);
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) =
        ui.allocate_exact_size(egui::Vec2::splat(BAR_BUTTON), sense);
    if enabled && response.hovered() {
        let edge = line(p.button_border);
        ui.painter()
            .rect(rect, 2., p.hover, edge, StrokeKind::Inside);
    }
    let square =
        Rect::from_center_size(rect.center(), egui::Vec2::splat(INDICATOR));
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
