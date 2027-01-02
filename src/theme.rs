//! The look: every color and size of the window, in a dark and a light theme.

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId,
    Margin, RichText, Shadow, Stroke, TextStyle, Theme, Ui,
};
use std::{collections::BTreeMap, sync::Arc};

/// The names say what a color is for, not how it looks.
pub struct Palette {
    pub window: Color32,
    pub panel: Color32,
    pub chrome: Color32,
    pub border: Color32,
    pub divider: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub disabled: Color32,
    /// The name of a file.
    pub name: Color32,
    pub accent: Color32,
    pub on_accent: Color32,
    pub selection: Color32,
    pub on_selection: Color32,
    pub hover: Color32,
    pub button: Color32,
    pub button_border: Color32,
    pub button_hover: Color32,
    pub button_down: Color32,
    /// The chosen one of several options, and a note across the page.
    pub chosen: Color32,
    pub chosen_bg: Color32,
    pub on_chosen: Color32,
    pub pass: Color32,
    pub fail: Color32,
    pub warn: Color32,
    pub idle: Color32,
    /// Words on a filled `pass`, `fail` or `warn`.
    pub on_state: Color32,
}

const fn hex(c: u32) -> Color32 {
    Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

pub const DARK: Palette = Palette {
    window: hex(0x1f1f1f),
    panel: hex(0x252526),
    chrome: hex(0x2b2b2b),
    border: hex(0x3c3c3c),
    divider: hex(0x969696),
    text: hex(0xd6d6d6),
    muted: hex(0x9a9a9a),
    disabled: hex(0x5e5e5e),
    name: hex(0xe0a070),
    accent: hex(0x4a90d9),
    on_accent: hex(0xffffff),
    selection: hex(0x094771),
    on_selection: hex(0xffffff),
    hover: hex(0x3a3a3a),
    button: hex(0x333333),
    button_border: hex(0x5a5a5a),
    button_hover: hex(0x464646),
    button_down: hex(0x555555),
    chosen: hex(0xe0a040),
    chosen_bg: hex(0x3a2f1a),
    on_chosen: hex(0xffd18a),
    pass: hex(0x5fbf6a),
    fail: hex(0xf26d6d),
    warn: hex(0xe0a040),
    idle: hex(0x8c8c8c),
    on_state: hex(0x1a1a1a),
};

pub const LIGHT: Palette = Palette {
    window: hex(0xf0f0f0),
    panel: hex(0xffffff),
    chrome: hex(0xf5f5f5),
    border: hex(0xc9c9c9),
    divider: hex(0x7a7a7a),
    text: hex(0x1b1b1b),
    muted: hex(0x5f5f5f),
    disabled: hex(0xababab),
    name: hex(0xa44a18),
    accent: hex(0x2a6dc9),
    on_accent: hex(0xffffff),
    selection: hex(0xcce4f7),
    on_selection: hex(0x1b1b1b),
    hover: hex(0xe3e3e3),
    button: hex(0xf7f7f7),
    button_border: hex(0x9a9a9a),
    button_hover: hex(0xe3e3e3),
    button_down: hex(0xcfcfcf),
    chosen: hex(0xb35c00),
    chosen_bg: hex(0xfff3e0),
    on_chosen: hex(0x7a3e00),
    pass: hex(0x1e7e34),
    fail: hex(0xc62828),
    warn: hex(0xb35c00),
    idle: hex(0x6e6e6e),
    on_state: hex(0xffffff),
};

/// Sizes in points, at 100 %.
pub const BODY: f32 = 12.;
pub const SMALL: f32 = 11.;
pub const VIEW_NAME: f32 = 15.;
pub const FIGURE: f32 = 20.;
pub const GAP: f32 = 6.;
pub const GAP_GROUP: f32 = 12.;
pub const DIALOG_MARGIN: i8 = 11;
pub const DIALOG_TITLE: f32 = 32.;
/// The help's topics, its page at most, and the width below which the topics
/// drop down.
pub const HELP_SIDE: f32 = 260.;
pub const HELP_PAGE: f32 = 760.;
pub const HELP_NARROW: f32 = 640.;
pub const LINE: f32 = 1.;
/// Marks where the user is.
pub const MARK_LINE: f32 = 2.;
pub const MENU_BAR: f32 = 27.;
pub const VIEWS_BAR: f32 = 42.;
pub const PAGE_BAR: f32 = 36.;
pub const STATUS_BAR: f32 = 32.;
pub const BAR_BUTTON: f32 = 28.;
pub const FIELD: f32 = 24.;
pub const INDICATOR: f32 = 14.;
pub const LIST_ROW: f32 = 22.;
pub const DOWNLOAD_ROW: f32 = 26.;
pub const MENU_ROW: f32 = 24.;
pub const TABLE_HEADER: f32 = 28.;
pub const SCROLL_BAR: f32 = 12.;
pub const CARD_HEIGHT: f32 = 69.;
pub const CARD_MIN: f32 = 150.;
pub const CARD_EDGE: f32 = 4.;
/// How long a button shows how its work ended, in seconds.
pub const OUTCOME: f32 = 2.;
/// The pill of an option group moves this long, in seconds.
pub const SLIDE: f32 = 0.15;

pub fn colors(ui: &Ui) -> &'static Palette {
    if ui.visuals().dark_mode {
        &DARK
    } else {
        &LIGHT
    }
}

pub fn semibold() -> FontFamily {
    FontFamily::Name("semibold".into())
}

pub fn bold(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text).font(FontId::new(size, semibold()))
}

fn faces() -> [(&'static str, &'static [u8], FontFamily); 3] {
    [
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
    ]
}

pub fn install(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    // Keep the built-in faces for symbols the others lack.
    let symbols = fonts.families[&FontFamily::Proportional].clone();
    fonts.families.insert(semibold(), symbols);
    for (name, bytes, family) in faces() {
        fonts
            .font_data
            .insert(name.into(), Arc::new(FontData::from_static(bytes)));
        let list = fonts.families.entry(family).or_default();
        list.insert(0, name.into());
    }
    // These have the signs, such as ▾ and ◐ in one and ✕ in the other.
    for family in [FontFamily::Proportional, semibold()] {
        let list = fonts.families.entry(family).or_default();
        list.splice(1..1, ["Hack", "jetbrains"].map(String::from));
    }
    ctx.set_fonts(fonts);
    // The window has its own zoom keys: over help they change only the text.
    ctx.options_mut(|o| o.zoom_with_keyboard = false);
    for (theme, p) in [(Theme::Dark, &DARK), (Theme::Light, &LIGHT)] {
        ctx.style_mut_of(theme, |style| apply(style, p));
    }
}

fn apply(style: &mut egui::Style, p: &Palette) {
    style.text_styles = BTreeMap::from([
        (TextStyle::Small, FontId::proportional(SMALL)),
        (TextStyle::Body, FontId::proportional(BODY)),
        (TextStyle::Button, FontId::proportional(BODY)),
        (TextStyle::Heading, FontId::new(BODY, semibold())),
        (TextStyle::Monospace, FontId::monospace(BODY)),
    ]);
    let s = &mut style.spacing;
    s.item_spacing = egui::vec2(GAP, GAP);
    s.button_padding = egui::vec2(10., 3.);
    s.interact_size.y = LIST_ROW;
    s.menu_margin = Margin::same(3);
    s.tooltip_width = 400.;
    s.scroll = egui::style::ScrollStyle {
        bar_width: SCROLL_BAR,
        handle_min_length: 24.,
        bar_inner_margin: 0.,
        bar_outer_margin: 0.,
        ..egui::style::ScrollStyle::solid()
    };
    // Menus, dialogs and tooltips are there at once.
    style.animation_time = 0.;
    style.interaction.selectable_labels = false;
    style.interaction.tooltip_delay = 0.5;
    // Movement resets the delay. Checking velocity too would redraw.
    style.interaction.show_tooltips_only_when_still = false;

    apply_colors(&mut style.visuals, p);
}

fn apply_colors(v: &mut egui::Visuals, p: &Palette) {
    v.panel_fill = p.window;
    v.window_fill = p.panel;
    v.window_stroke = Stroke::new(LINE, p.border);
    v.window_corner_radius = CornerRadius::ZERO;
    v.menu_corner_radius = CornerRadius::ZERO;
    v.window_shadow = Shadow::NONE;
    v.popup_shadow = Shadow::NONE;
    v.extreme_bg_color = p.panel;
    v.text_edit_bg_color = Some(p.panel);
    v.weak_text_color = Some(p.muted);
    v.selection.bg_fill = p.selection;
    v.selection.stroke = Stroke::new(LINE, p.on_selection);
    // What cannot be used takes `disabled`, and is not faded.
    v.disabled_alpha = 1.;
    apply_widgets(&mut v.widgets, p);
}

fn apply_widgets(w: &mut egui::style::Widgets, p: &Palette) {
    for (state, fill, line) in [
        (&mut w.noninteractive, p.panel, p.border),
        (&mut w.inactive, p.button, p.button_border),
        (&mut w.hovered, p.button_hover, p.button_border),
        // Also what has the keyboard, so its line is wider.
        (&mut w.active, p.button_down, p.accent),
        (&mut w.open, p.button_hover, p.button_border),
    ] {
        state.bg_fill = fill;
        state.weak_bg_fill = fill;
        state.bg_stroke = Stroke::new(LINE, line);
        state.fg_stroke = Stroke::new(LINE, p.text);
        state.corner_radius = CornerRadius::same(2);
        state.expansion = 0.;
    }
    w.active.bg_stroke.width = MARK_LINE;
}
