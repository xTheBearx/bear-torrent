//! The settings window. Nothing changes before OK or Apply, except the button
//! that asks the system to open links with this app.

mod default_app;
use crate::{
    background::Pending,
    controls::*,
    engine::Limits,
    network::{self, Adapter, Choice},
    safety,
    theme::GAP_GROUP,
    widgets::{speed, SPEEDS},
};
use default_app::DefaultApp;
use eframe::egui;
use std::{
    num::NonZeroU32,
    time::{Duration, Instant},
};

/// What this window can change.
#[derive(Clone, PartialEq, Debug)]
pub struct Values {
    pub limits: Limits,
    pub choice: Choice,
    pub theme: egui::ThemePreference,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Page {
    Network,
    Speed,
    DefaultApp,
    Look,
}

/// Each page with its name and what is on it, for the search.
const PAGES: [(Page, &str, &str); 4] = [
    (
        Page::Network,
        "Network",
        "connect through only a vpn adapter ip address privacy connection",
    ),
    (
        Page::Speed,
        "Speed",
        "limit download upload slow fast bandwidth",
    ),
    (
        Page::DefaultApp,
        "Default app",
        "magnet links torrent files open with browser standard association",
    ),
    (Page::Look, "Look", "theme dark light follow system color"),
];

pub struct Settings {
    page: Page,
    search: String,
    /// Give the keyboard to the search once.
    focus: bool,
    /// The search had the keyboard at the end of the last frame.
    searching: bool,
    before: Values,
    values: Values,
    adapters: Vec<Adapter>,
    adapters_read: Option<Instant>,
    scan: Option<Pending<anyhow::Result<Vec<Adapter>>>>,
    scan_failed: bool,
    default_app: DefaultApp,
}

/// What a frame of the window asks for.
#[derive(Default)]
pub struct Result {
    pub apply: Option<Values>,
    pub close: bool,
}

impl Settings {
    pub fn new(values: Values, page: Page) -> Self {
        Self {
            page,
            search: String::new(),
            focus: true,
            searching: false,
            before: values.clone(),
            values,
            adapters: Vec::new(),
            adapters_read: None,
            scan: None,
            scan_failed: false,
            default_app: DefaultApp::default(),
        }
    }

    fn columns(&mut self, ui: &mut egui::Ui, search: egui::Id) {
        let height =
            (ui.ctx().content_rect().height() - 130.).clamp(170., 270.);
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(130.);
                ui.set_height(height);
                self.pages(ui, search);
            });
            ui.add_space(6.);
            ui.vertical(|ui| {
                ui.set_width(ui.available_width());
                egui::ScrollArea::vertical()
                    .id_salt(format!("{:?}", self.page))
                    .max_height(height)
                    .auto_shrink(false)
                    .show(ui, |ui| match self.page {
                        Page::Network => self.network(ui),
                        Page::Speed => self.speed(ui),
                        Page::DefaultApp => self.default_app.show(ui),
                        Page::Look => self.look(ui),
                    });
            });
        });
    }

    pub fn show(&mut self, ctx: &egui::Context) -> Result {
        let mut result = Result::default();
        self.empty_on_escape(ctx);
        let dismissed = dialog(ctx, "Settings", 600., |ui| {
            let search = egui::Id::unique("search settings");
            self.columns(ui, search);
            let changed = self.values != self.before;
            let buttons = [("OK", true), ("Cancel", true), ("Apply", changed)];
            let why = "Nothing has changed.";
            let clicked = dialog_buttons_why(ui, &buttons, why);
            let ok = clicked == Some(0) || enter(ui, Some(search));
            if (ok || clicked == Some(2)) && changed {
                self.before = self.values.clone();
                result.apply = Some(self.values.clone());
            }
            result.close = ok || clicked == Some(1);
        });
        result.close |= dismissed.is_some();
        let search = egui::Id::unique("search settings");
        self.searching = ctx.memory(|m| m.has_focus(search));
        result
    }

    /// Esc in the search empties it, and only then closes the window.
    fn empty_on_escape(&mut self, ctx: &egui::Context) {
        let esc = egui::Key::Escape;
        if self.searching
            && !self.search.is_empty()
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, esc))
        {
            self.search.clear();
            self.focus = true;
        }
    }

    fn pages(&mut self, ui: &mut egui::Ui, id: egui::Id) {
        let edit = egui::TextEdit::singleline(&mut self.search)
            .hint_text("Search")
            .desired_width(f32::INFINITY);
        let edit = field(ui, edit, id);
        if std::mem::take(&mut self.focus) {
            edit.request_focus();
        }
        let search = self.search.trim().to_lowercase();
        let found = PAGES.into_iter().filter(|(_, name, about)| {
            let text = format!("{} {about}", name.to_lowercase());
            search.split_whitespace().all(|word| text.contains(word))
        });
        let found: Vec<_> = found.collect();
        if let Some((first, ..)) = found.first() {
            if !found.iter().any(|(page, ..)| *page == self.page) {
                self.page = *first;
            }
        } else {
            ui.weak("Nothing found.");
        }
        ui.spacing_mut().item_spacing.y = 0.;
        for (page, name, _) in found {
            if side_row(ui, page == self.page, name) {
                self.page = page;
            }
        }
    }

    fn speed(&mut self, ui: &mut egui::Ui) {
        let mut offered = vec![None];
        offered.extend(SPEEDS.into_iter().map(NonZeroU32::new));
        egui::Grid::new("speeds")
            .num_columns(2)
            .spacing([GAP_GROUP, 6.])
            .show(ui, |ui| {
                let limits = &mut self.values.limits;
                for (name, limit) in
                    [("Download", &mut limits.down), ("Upload", &mut limits.up)]
                {
                    let label = ui.label(name);
                    drop_down(
                        ui,
                        (&label, 130.),
                        limit,
                        (&offered, |l| speed(*l)),
                    );
                    ui.end_row();
                }
            });
        ui.weak("The most for all downloads together.");
    }

    fn look(&mut self, ui: &mut egui::Ui) {
        use egui::ThemePreference::{Dark, Light, System};
        ui.horizontal(|ui| {
            ui.label("Theme");
            let all = [
                (System, "Follow system theme"),
                (Light, "Light"),
                (Dark, "Dark"),
            ];
            options(ui, "theme", &mut self.values.theme, &all);
        });
    }

    fn refresh_adapters(&mut self, ui: &egui::Ui) {
        let old = self
            .adapters_read
            .is_none_or(|t| t.elapsed() > Duration::from_secs(2));
        if old && self.scan.is_none() {
            self.scan = Some(Pending::start(ui.ctx(), network::adapters));
        }
        if let Some(result) =
            self.scan.as_ref().and_then(|scan| scan.poll(ui.ctx()))
        {
            self.scan = None;
            self.adapters_read = Some(Instant::now());
            match result {
                Ok(Ok(adapters)) => {
                    self.adapters = adapters;
                    self.scan_failed = false;
                }
                _ => {
                    self.adapters.clear();
                    self.scan_failed = true;
                }
            }
        }
    }

    fn choices(&self) -> Vec<Choice> {
        let mut offered = vec![Choice::Vpn];
        let adapters = self.adapters.iter();
        offered.extend(adapters.map(|a| Choice::Adapter(a.name.clone())));
        for choice in [&self.before.choice, &self.values.choice] {
            if !offered.contains(choice) && *choice != Choice::Any {
                offered.push(choice.clone());
            }
        }
        offered.push(Choice::Any);
        offered
    }

    fn network(&mut self, ui: &mut egui::Ui) {
        self.refresh_adapters(ui);
        if self.scan_failed {
            note(
                ui,
                Tone::Warning,
                "Cannot list network adapters. Retrying…",
                None,
            );
        } else if self.adapters_read.is_none() {
            ui.weak("Looking for network adapters…");
        }
        ui.ctx().request_repaint_after(Duration::from_secs(1));
        let offered = self.choices();
        ui.horizontal(|ui| {
            let label = ui.label("Connect through");
            let width = ui.available_width().min(290.);
            let choice = &mut self.values.choice;
            drop_down(
                ui,
                (&label, width),
                choice,
                (&offered, |c| network_name(c, &self.adapters)),
            );
        });
        self.explain_choice(ui);
    }

    fn explain_choice(&self, ui: &mut egui::Ui) {
        match self.values.choice {
            Choice::Vpn => ui.weak(
                "Downloads never use your normal connection, and wait while \
                 the VPN is off. If your VPN is on but not found, choose it \
                 by name.",
            ),
            Choice::Adapter(_) => ui.weak(
                "Downloads never use another connection, and wait while this \
                 one is off.",
            ),
            Choice::Any => {
                let text = "Without a VPN, other people in a torrent and its \
                            trackers see your own IP address.";
                note(ui, Tone::Warning, text, None);
                return;
            }
        };
        ui.weak(
            "The names of trackers are looked up as your system is set up.",
        );
    }
}

fn network_name(choice: &Choice, adapters: &[Adapter]) -> String {
    match choice {
        Choice::Vpn => "Only a VPN".into(),
        Choice::Any => "Any network, even without a VPN".into(),
        Choice::Adapter(name) => {
            match adapters.iter().find(|a| a.name == *name) {
                Some(a) => {
                    format!("Only {} · {}", safety::clean(&a.name), a.ip)
                }
                None => {
                    format!("Only {} · not connected", safety::clean(name))
                }
            }
        }
    }
}

#[test]
fn adapter_choices_keep_disconnected_and_unsaved_entries_without_duplicates() {
    let named = |s: &str| Choice::Adapter(s.into());
    let initial = Values {
        limits: Limits::default(),
        choice: named("offline"),
        theme: egui::ThemePreference::System,
    };
    let mut settings = Settings::new(initial, Page::Network);
    assert_eq!(
        settings.choices(),
        [Choice::Vpn, named("offline"), Choice::Any]
    );
    settings.values.choice = named("other");
    assert_eq!(
        settings.choices(),
        [Choice::Vpn, named("offline"), named("other"), Choice::Any]
    );
    settings.values.choice = Choice::Any;
    assert_eq!(
        settings.choices(),
        [Choice::Vpn, named("offline"), Choice::Any]
    );
}

#[cfg(test)]
fn plain_values() -> Values {
    Values {
        limits: Limits::default(),
        choice: Choice::Any,
        theme: egui::ThemePreference::Dark,
    }
}

#[test]
fn escape_empties_the_search_before_it_closes() {
    let ctx = egui::Context::default();
    let mut settings = Settings::new(plain_values(), Page::Look);
    settings.search = "theme".into();
    let frame = |settings: &mut Settings, events| {
        let input = egui::RawInput {
            events,
            ..Default::default()
        };
        let mut close = false;
        ctx.run_ui(input, |ui| close = settings.show(ui.ctx()).close)
            .drop_without_applying_deltas();
        close
    };
    for _ in 0..3 {
        frame(&mut settings, vec![]);
    }
    let escape = egui::Event::Key {
        key: egui::Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    };
    assert!(!frame(&mut settings, vec![escape]));
    assert_eq!(settings.search, "");
}
