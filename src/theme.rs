//! The look: light and dark colors, Inter and JetBrains Mono, square thin-bordered
//! controls, and small spaced headings.

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Frame, Margin,
    RichText, Stroke, TextStyle, Theme, Ui,
};
use std::{collections::BTreeMap, sync::Arc};

pub struct Palette {
    pub window: Color32,
    pub panel: Color32,
    pub chrome: Color32,
    pub border: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub accent: Color32,
    pub selection: Color32,
    pub hover: Color32,
    pub button: Color32,
    pub button_border: Color32,
    pub button_down: Color32,
    pub primary: Color32,
    pub primary_bg: Color32,
    pub primary_text: Color32,
    pub file: Color32,
    pub pass: Color32,
    pub fail: Color32,
    pub state_text: Color32,
    pub warn: Color32,
    pub warn_bg: Color32,
    pub warn_text: Color32,
}

const fn hex(c: u32) -> Color32 {
    Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

const DARK: Palette = Palette {
    window: hex(0x1f1f1f),
    panel: hex(0x252526),
    chrome: hex(0x2b2b2b),
    border: hex(0x3c3c3c),
    text: hex(0xd6d6d6),
    muted: hex(0x9a9a9a),
    accent: hex(0x4a90d9),
    selection: hex(0x094771),
    hover: hex(0x3a3a3a),
    button: hex(0x333333),
    button_border: hex(0x5a5a5a),
    button_down: hex(0x555555),
    primary: hex(0x5aa0e6),
    primary_bg: hex(0x1d2b3a),
    primary_text: hex(0xb9d7f5),
    file: hex(0xd1977f),
    pass: hex(0x5fbf6a),
    fail: hex(0xf26d6d),
    state_text: hex(0x1a1a1a),
    warn: hex(0xe0a040),
    warn_bg: hex(0x3a2f1a),
    warn_text: hex(0xffd18a),
};

const LIGHT: Palette = Palette {
    window: hex(0xf0f0f0),
    panel: hex(0xffffff),
    chrome: hex(0xf5f5f5),
    border: hex(0xc9c9c9),
    text: hex(0x1b1b1b),
    muted: hex(0x5f5f5f),
    accent: hex(0x2a6dc9),
    selection: hex(0xcce4f7),
    hover: hex(0xe3e3e3),
    button: hex(0xf7f7f7),
    button_border: hex(0x9a9a9a),
    button_down: hex(0xcfcfcf),
    primary: hex(0x1a63b8),
    primary_bg: hex(0xe3eefa),
    primary_text: hex(0x0c3b70),
    file: hex(0xa44a18),
    pass: hex(0x1e7e34),
    fail: hex(0xc62828),
    state_text: hex(0xffffff),
    warn: hex(0xb35c00),
    warn_bg: hex(0xfff3e0),
    warn_text: hex(0x7a3e00),
};

pub fn colors(ui: &Ui) -> &'static Palette {
    if ui.visuals().dark_mode {
        &DARK
    } else {
        &LIGHT
    }
}

fn semibold() -> FontFamily {
    FontFamily::Name("semibold".into())
}

pub fn bold(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text).font(FontId::new(size, semibold()))
}

pub fn install(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let faces: [(&str, &[u8], FontFamily); 3] = [
        (
            "inter",
            include_bytes!("../assets/fonts/Inter-Regular.otf"),
            FontFamily::Proportional,
        ),
        (
            "inter-semibold",
            include_bytes!("../assets/fonts/Inter-SemiBold.otf"),
            semibold(),
        ),
        (
            "jetbrains",
            include_bytes!("../assets/fonts/JetBrainsMonoNL-Regular.ttf"),
            FontFamily::Monospace,
        ),
    ];
    // Keep the built-in faces for symbols the others lack.
    let symbols = fonts.families[&FontFamily::Proportional].clone();
    fonts.families.insert(semibold(), symbols);
    for (name, bytes, family) in faces {
        fonts
            .font_data
            .insert(name.into(), Arc::new(FontData::from_static(bytes)));
        let list = fonts.families.entry(family).or_default();
        list.insert(0, name.into());
    }
    ctx.set_fonts(fonts);
    for (theme, p) in [(Theme::Dark, &DARK), (Theme::Light, &LIGHT)] {
        ctx.style_mut_of(theme, |style| apply(style, p));
    }
}

fn apply(style: &mut egui::Style, p: &Palette) {
    style.text_styles = BTreeMap::from([
        (TextStyle::Small, FontId::proportional(11.)),
        (TextStyle::Body, FontId::proportional(13.)),
        (TextStyle::Button, FontId::proportional(13.)),
        (TextStyle::Heading, FontId::new(15., semibold())),
        (TextStyle::Monospace, FontId::monospace(12.5)),
    ]);
    style.spacing.item_spacing = egui::vec2(8., 8.);
    style.spacing.button_padding = egui::vec2(10., 4.);
    style.spacing.interact_size.y = 26.;
    style.spacing.icon_width = 14.;
    style.spacing.icon_spacing = 6.;
    style.interaction.selectable_labels = false;

    let v = &mut style.visuals;
    v.panel_fill = p.window;
    v.window_fill = p.panel;
    v.window_stroke = Stroke::new(1., p.border);
    v.window_corner_radius = CornerRadius::same(2);
    v.menu_corner_radius = CornerRadius::same(2);
    v.extreme_bg_color = p.panel;
    v.text_edit_bg_color = Some(p.panel);
    v.weak_text_color = Some(p.muted);
    v.selection.bg_fill = p.selection;
    v.selection.stroke = Stroke::new(1., p.accent);
    let w = &mut v.widgets;
    for (state, fill, line) in [
        (&mut w.noninteractive, p.panel, p.border),
        (&mut w.inactive, p.button, p.button_border),
        (&mut w.hovered, p.hover, p.button_border),
        (&mut w.active, p.button_down, p.accent),
        (&mut w.open, p.hover, p.button_border),
    ] {
        state.bg_fill = fill;
        state.weak_bg_fill = fill;
        state.bg_stroke = Stroke::new(1., line);
        state.fg_stroke = Stroke::new(1., p.text);
        state.corner_radius = CornerRadius::same(2);
        state.expansion = 0.;
    }
}

pub fn primary(ui: &Ui, text: &str) -> egui::Button<'static> {
    let p = colors(ui);
    egui::Button::new(bold(text, 13.).color(p.primary_text))
        .fill(p.primary_bg)
        .stroke(Stroke::new(1., p.primary))
}

/// A section heading: small spaced capitals.
pub fn heading(ui: &mut Ui, text: &str) {
    let text = RichText::new(text.to_uppercase()).size(11.);
    ui.label(text.extra_letter_spacing(1.).color(colors(ui).muted));
}

pub fn card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let p = colors(ui);
    Frame::new()
        .fill(p.panel)
        .stroke(Stroke::new(1., p.border))
        .corner_radius(4)
        .inner_margin(12)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

#[derive(Clone, Copy, PartialEq)]
pub enum Tone {
    Warning,
    Danger,
}

/// A bordered strip that says what needs attention.
pub fn banner(ui: &mut Ui, tone: Tone, text: &str, add: impl FnOnce(&mut Ui)) {
    let p = colors(ui);
    let (fill, line, color) = match tone {
        Tone::Warning => (p.warn_bg, p.warn, p.warn_text),
        Tone::Danger => (p.panel, p.fail, p.fail),
    };
    Frame::new()
        .fill(fill)
        .stroke(Stroke::new(1., line))
        .corner_radius(2)
        .inner_margin(Margin::symmetric(10, 7))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 5.;
            let icon = if tone == Tone::Danger { "✗" } else { "⚠" };
            ui.horizontal_top(|ui| {
                ui.colored_label(color, icon);
                ui.add(egui::Label::new(RichText::new(text).color(color)).wrap());
            });
            add(ui);
        });
}

/// A filled state, as on the right of the status bar.
pub fn pill(ui: &mut Ui, text: &str, fill: Color32) {
    let color = colors(ui).state_text;
    let font = FontId::new(12., semibold());
    let words = ui.painter().layout_no_wrap(text.into(), font, color);
    let size = egui::vec2(words.size().x + 20., 20.);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::hover());
    ui.painter().rect_filled(rect, 2., fill);
    ui.painter()
        .galley(rect.center() - words.size() / 2., words, color);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, text));
}

/// A strip along the top or bottom of the window.
pub fn bar(ui: &Ui) -> Frame {
    let p = colors(ui);
    Frame::new()
        .fill(p.chrome)
        .inner_margin(Margin::symmetric(12, 0))
}

/// One of the pages along the top.
pub fn tab(ui: &mut Ui, text: &str, current: bool) -> egui::Response {
    let p = colors(ui);
    let font = FontId::new(14.5, semibold());
    let words = ui
        .painter()
        .layout_no_wrap(text.into(), font, Color32::PLACEHOLDER);
    let size = egui::vec2(words.size().x + 28., ui.available_height());
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    let painter = ui.painter();
    let color = if current || response.hovered() {
        p.text
    } else {
        p.muted
    };
    if current {
        painter.rect_filled(rect, 0., p.hover);
        let line = rect.with_min_y(rect.bottom() - 2.);
        painter.rect_filled(line, 0., p.accent);
    }
    painter.galley(rect.center() - words.size() / 2., words, color);
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, current, text));
    if response.has_focus() {
        let inside = rect.shrink(2.);
        let line = Stroke::new(1., p.accent);
        painter.rect_stroke(inside, 2., line, egui::StrokeKind::Inside);
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub fn progress(ui: &mut Ui, part: f32, fill: Color32) {
    let p = colors(ui);
    let size = egui::vec2(ui.available_width(), 8.);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::hover());
    let part = if part.is_finite() {
        part.clamp(0., 1.)
    } else {
        0.
    };
    ui.painter().rect_filled(rect, 4., p.border);
    if part > 0. {
        let done = rect.with_max_x(rect.left() + (rect.width() * part).max(8.));
        ui.painter().rect_filled(done, 4., fill);
    }
    response.widget_info(|| {
        let mut info = egui::WidgetInfo::new(egui::Role::ProgressIndicator);
        info.value = Some(f64::from(part));
        info
    });
}
