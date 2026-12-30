//! The settings window. Nothing changes before OK or Apply, except the button
//! that asks the system to open links with this app.

use crate::{
    background::Pending,
    controls::*,
    default_app::{self, Opens, Outcome},
    engine::Limits,
    network::{self, Adapter, Choice},
    safety,
    theme::{colors, GAP_GROUP, LIST_ROW, MENU_ROW},
    widgets::{speed, SPEEDS},
};
use eframe::egui::{self, RichText};
use std::{
    num::NonZeroU32,
    sync::mpsc,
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

/// How far the system is with the question which app opens links.
#[derive(Default)]
struct DefaultApp {
    opens: Option<Opens>,
    work: Work,
    /// Said under the button.
    message: String,
    answers: Option<mpsc::Receiver<Answer>>,
    focused: bool,
    refresh_pending: bool,
}

enum Answer {
    Now(Opens),
    Tried(anyhow::Result<Outcome>, Opens),
}

impl DefaultApp {
    fn ask(
        &mut self,
        ctx: &egui::Context,
        work: impl FnOnce() -> Answer + Send + 'static,
    ) {
        let (tell, answers) = mpsc::channel();
        self.answers = Some(answers);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tell.send(work());
            ctx.request_repaint();
        });
    }

    fn update(&mut self, ctx: &egui::Context) {
        self.update_with(ctx, default_app::now);
    }

    fn update_with(
        &mut self,
        ctx: &egui::Context,
        check: impl FnOnce() -> Opens + Send + 'static,
    ) {
        // Keep a refresh requested while the previous system call is still
        // running.
        let focused = ctx.input(|i| i.focused);
        self.refresh_pending |= focused && !self.focused;
        self.focused = focused;
        if let Some(answers) = &self.answers {
            match answers.try_recv() {
                Ok(Answer::Now(opens)) => self.opens = Some(opens),
                Ok(Answer::Tried(result, opens)) => {
                    self.opens = Some(opens);
                    let at = ctx.input(|i| i.time);
                    (self.work, self.message) = match result {
                        Ok(Outcome::Done) => {
                            (Work::Ended { ok: true, at }, String::new())
                        }
                        Ok(Outcome::AskedSystem) => (
                            Work::Idle,
                            "Windows leaves this choice to you. In the page \
                             that opened, choose Bear Torrent for .torrent \
                             and MAGNET."
                                .into(),
                        ),
                        Err(e) => (
                            Work::Ended { ok: false, at },
                            safety::clean(&format!("{e:#}.")),
                        ),
                    };
                }
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.opens.get_or_insert_default();
                    self.work = Work::Idle;
                }
            }
            self.answers = None;
        }
        if self.refresh_pending || self.opens.is_none() {
            self.refresh_pending = false;
            self.ask(ctx, move || Answer::Now(check()));
        }
    }

    fn show(&mut self, ui: &mut egui::Ui) {
        self.update(ui.ctx());
        let p = colors(ui);
        egui::Grid::new("opens")
            .num_columns(2)
            .spacing([GAP_GROUP, 0.])
            .min_row_height(LIST_ROW)
            .show(ui, |ui| {
                let opens = self.opens;
                for (name, ours) in [
                    ("Magnet links", opens.map(|o| o.magnet)),
                    (".torrent files", opens.map(|o| o.torrent)),
                ] {
                    ui.label(name);
                    match ours {
                        Some(true) => {
                            ui.colored_label(p.pass, "✓ open with Bear Torrent")
                        }
                        Some(false) => ui.colored_label(
                            p.warn,
                            "⚠ do not open with Bear Torrent",
                        ),
                        None => ui.colored_label(p.idle, "◐ checking…"),
                    };
                    ui.end_row();
                }
            });
        ui.add_space(6.);
        let done = self.opens.is_some_and(Opens::all);
        if done && !matches!(self.work, Work::Ended { .. }) {
            self.message.clear();
            ui.weak("Bear Torrent is the default torrent app.");
            // Ends the outcome of an earlier click.
            self.work = Work::Idle;
            return;
        }
        let words = [
            "Make this the default torrent app",
            "Changing…",
            "Done",
            "Not changed",
        ];
        if work_button(ui, &mut self.work, self.opens.is_some(), words) {
            self.work = Work::Running;
            self.message.clear();
            self.ask(ui.ctx(), || {
                let result = default_app::become_default();
                Answer::Tried(result, default_app::now())
            });
        }
        if !self.message.is_empty() {
            let text = RichText::new(&self.message).color(p.text);
            ui.add(egui::Label::new(text).wrap().selectable(true));
        } else if cfg!(windows) && self.work == Work::Idle {
            ui.weak(
                "Windows may open its Default apps page, where you confirm \
                 the choice.",
            );
        }
    }
}

pub struct Settings {
    page: Page,
    search: String,
    /// Give the keyboard to the search once.
    focus: bool,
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
            before: values.clone(),
            values,
            adapters: Vec::new(),
            adapters_read: None,
            scan: None,
            scan_failed: false,
            default_app: DefaultApp::default(),
        }
    }

    pub fn show(&mut self, ctx: &egui::Context) -> Result {
        let mut result = Result::default();
        let open = dialog(ctx, "settings", 600., |ui| {
            heading(ui, "Settings");
            let height =
                (ui.ctx().content_rect().height() - 130.).clamp(170., 270.);
            let search = egui::Id::unique("search settings");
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
            let changed = self.values != self.before;
            let buttons = [("OK", true), ("Cancel", true), ("Apply", changed)];
            let clicked = dialog_buttons(ui, &buttons);
            let ok = clicked == Some(0) || enter(ui, Some(search));
            if (ok || clicked == Some(2)) && changed {
                self.before = self.values.clone();
                result.apply = Some(self.values.clone());
            }
            result.close = ok || clicked == Some(1);
        });
        result.close |= !open;
        result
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
            let p = colors(ui);
            let size = egui::vec2(ui.available_width(), MENU_ROW);
            let (rect, row) =
                ui.allocate_exact_size(size, egui::Sense::click());
            let current = page == self.page;
            let color = if current { p.on_selection } else { p.text };
            if current {
                ui.painter().rect_filled(rect, 0., p.selection);
            } else if row.hovered() {
                ui.painter().rect_filled(rect, 0., p.hover);
            }
            Columns::new(rect, &[]).text(ui, 0, name.into(), color);
            row.widget_info(|| {
                egui::WidgetInfo::selected(egui::Role::Tab, true, current, name)
            });
            if row.has_focus() {
                let line = egui::Stroke::new(2., p.accent);
                let inside = egui::StrokeKind::Inside;
                ui.painter().rect_stroke(rect, 0., line, inside);
            }
            if row.clicked() {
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
                    drop_down(ui, &label, 130., limit, &offered, |l| speed(*l));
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

    fn network(&mut self, ui: &mut egui::Ui) {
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
        let name = |choice: &Choice| match choice {
            Choice::Vpn => "Only a VPN".into(),
            Choice::Any => "Any network, even without a VPN".into(),
            Choice::Adapter(name) => {
                match self.adapters.iter().find(|a| a.name == *name) {
                    Some(a) => {
                        format!("Only {} · {}", safety::clean(&a.name), a.ip)
                    }
                    None => {
                        format!("Only {} · not connected", safety::clean(name))
                    }
                }
            }
        };
        let mut offered = vec![Choice::Vpn];
        let adapters = self.adapters.iter();
        offered.extend(adapters.map(|a| Choice::Adapter(a.name.clone())));
        for choice in [&self.before.choice, &self.values.choice] {
            if !offered.contains(choice) && *choice != Choice::Any {
                offered.push(choice.clone());
            }
        }
        offered.push(Choice::Any);
        ui.horizontal(|ui| {
            let label = ui.label("Connect through");
            let width = ui.available_width().min(290.);
            let choice = &mut self.values.choice;
            drop_down(ui, &label, width, choice, &offered, name);
        });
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

#[test]
fn default_app_refreshes_on_return_even_with_an_outstanding_query() {
    for busy in [false, true] {
        let ctx = egui::Context::default();
        let (tx, rx) = mpsc::channel();
        let mut app = DefaultApp {
            opens: Some(Default::default()),
            focused: true,
            answers: busy.then_some(rx),
            ..Default::default()
        };
        ctx.input_mut(|i| i.focused = false);
        app.update_with(&ctx, || panic!("unexpected query on focus loss"));
        assert!(!app.focused);
        ctx.input_mut(|i| i.focused = true);
        if busy {
            app.update_with(&ctx, || panic!("must wait for existing query"));
            assert!(app.refresh_pending);
            tx.send(Answer::Now(Opens::default())).unwrap();
        }
        app.update_with(&ctx, || Opens {
            magnet: true,
            torrent: true,
        });
        let refreshed = app
            .answers
            .take()
            .unwrap()
            .recv_timeout(Duration::from_secs(3))
            .unwrap();
        assert!(matches!(refreshed,Answer::Now(result) if result.all()));
        assert!(!app.refresh_pending);
        app.update_with(&ctx, || panic!("duplicate query"));
        assert!(app.answers.is_none());
    }
}
