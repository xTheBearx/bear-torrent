#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod engine;
mod instance;
mod list;
#[cfg(target_os = "macos")]
mod macos;
mod network;
mod notify;
mod safety;
mod source;
mod storage;
mod theme;
mod transfer;
mod widgets;

use eframe::egui::{self, RichText};
use engine::{Engine, Limits};
use list::{Item, Store};
use network::{Adapter, Choice, Network};
use std::{
    collections::VecDeque,
    num::NonZeroU32,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    time::{Duration, Instant},
};
use theme::{banner, bar, bold, card, colors, heading, pill, primary, progress, tab, Tone};
use transfer::{Action, Job, News, Phase, Progress};
use widgets::{limits_row, open_folder, path_label, review_panel, saved_speed, size};

/// Names the folder for settings and the list.
const APP_ID: &str = "bear-torrent";

#[derive(Clone, Copy, PartialEq, Debug)]
enum Page {
    List,
    Add,
    /// One transfer: its review, then its details.
    Item(u64),
    Settings,
}

struct Client {
    engine: Engine,
    page: Page,
    items: Vec<Item>,
    store: Option<Store>,
    source: String,
    /// Links that arrived while another was being added.
    waiting: VecDeque<String>,
    /// Links from later starts and from macOS.
    incoming: mpsc::Receiver<Vec<String>>,
    folder: PathBuf,
    seed: bool,
    focus_source: bool,
    limits: Limits,
    /// What transfers may connect through.
    choice: Choice,
    adapters: Vec<Adapter>,
    adapters_read: Option<Instant>,
    /// Something to say once, at the top of the page.
    notice: String,
    closing: Closing,
    /// The user is looking at this window.
    focused: Arc<AtomicBool>,
    theme: egui::ThemePreference,
}

/// Closing the window interrupts downloads, so ask first.
#[derive(Default, Clone, Copy, PartialEq, Debug)]
enum Closing {
    #[default]
    No,
    Asking,
    Agreed,
}

fn default_folder() -> PathBuf {
    dirs::download_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Bear Torrent")
}

fn teller(ctx: &egui::Context, focused: &Arc<AtomicBool>) -> impl FnOnce(News) + Send + 'static {
    let (ctx, focused) = (ctx.clone(), focused.clone());
    move |news| {
        if !focused.load(Ordering::Relaxed) {
            let flash = egui::UserAttentionType::Informational;
            ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(flash));
            notify::show(news);
        }
        ctx.request_repaint();
    }
}

/// What a click on a transfer's buttons asks for.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Ask {
    Show,
    Pause,
    Resume,
    Remove,
    OpenFolder,
}

fn state_color(ui: &egui::Ui, phase: Phase) -> egui::Color32 {
    let c = colors(ui);
    match phase {
        Phase::Failed => c.fail,
        Phase::Complete => c.pass,
        Phase::Review => c.warn,
        Phase::Paused | Phase::Stopped => c.muted,
        Phase::Finding | Phase::Active => c.accent,
    }
}

/// Never shows 100% early.
fn percent(p: &Progress) -> String {
    let part = p.bytes as f32 / p.total.max(1) as f32;
    format!("{:.0}%", (part * 100.).floor())
}

/// The button that fits what a transfer is doing.
fn main_button(ui: &mut egui::Ui, p: &Progress) -> Option<Ask> {
    let (text, ask, enabled) = match p.phase {
        Phase::Finding => return None,
        Phase::Review => {
            let review = ui.add(primary(ui, "Review"));
            return review.clicked().then_some(Ask::Show);
        }
        Phase::Active => ("Pause", Ask::Pause, p.ready),
        Phase::Paused => ("Resume", Ask::Resume, true),
        Phase::Stopped => ("Resume", Ask::Resume, true),
        Phase::Failed => ("Try again", Ask::Resume, true),
        Phase::Complete => ("Open folder", Ask::OpenFolder, true),
    };
    let button = egui::Button::new(text).min_size(egui::vec2(84., 0.));
    ui.add_enabled(enabled, button).clicked().then_some(ask)
}

/// One transfer in the list.
fn list_row(ui: &mut egui::Ui, item: &Item) -> Option<Ask> {
    let p = item.progress();
    let color = state_color(ui, p.phase);
    let mut ask = None;
    ui.push_id(item.id, |ui| {
        card(ui, |ui| {
            let line = egui::vec2(ui.available_width(), 24.);
            let right = egui::Layout::right_to_left(egui::Align::Center);
            ui.allocate_ui_with_layout(line, right, |ui| {
                let remove = ui.button("Remove");
                let remove = remove.on_hover_text("Take it off the list. The files are kept.");
                if remove.clicked() {
                    ask = Some(Ask::Remove);
                }
                ask = ask.or(main_button(ui, &p));
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    let title = if p.title.is_empty() {
                        "New torrent"
                    } else {
                        &p.title
                    };
                    let name = egui::Label::new(bold(title, 14.)).truncate();
                    let name = ui.add(name.sense(egui::Sense::click()));
                    if name
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        ask = Some(Ask::Show);
                    }
                });
            });
            let begun = p.total > 0 && !matches!(p.phase, Phase::Finding | Phase::Review);
            if begun {
                progress(ui, p.bytes as f32 / p.total as f32, color);
            }
            ui.horizontal(|ui| {
                let mut facts = String::new();
                if begun && p.phase != Phase::Complete {
                    facts = format!("{} of {}", percent(&p), size(p.total));
                } else if p.total > 0 {
                    facts = size(p.total);
                }
                if !p.rates.is_empty() {
                    facts += &format!(" · {}", p.rates);
                }
                let status = egui::Label::new(RichText::new(&p.status).color(color));
                if p.phase == Phase::Failed {
                    ui.add(status.truncate()).on_hover_text(&p.status);
                } else {
                    ui.add(status);
                    ui.add(egui::Label::new(RichText::new(facts).weak()).truncate());
                }
            });
        });
    });
    ask
}

/// Everything there is to say about one transfer after its review.
fn details(ui: &mut egui::Ui, item: &Item, p: &Progress) {
    if !p.title.is_empty() {
        ui.add(egui::Label::new(RichText::new(&p.title).heading()).truncate())
            .on_hover_text(&p.title);
    }
    match p.phase {
        Phase::Failed => banner(ui, Tone::Danger, &p.status, |_| {}),
        Phase::Finding => {
            let waited = item
                .task
                .as_ref()
                .map_or(0, |t| t.started.elapsed().as_secs());
            card(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(&p.status);
                    ui.weak(format!("{waited} s"));
                });
            });
            if waited >= 30 {
                banner(
                    ui,
                    Tone::Warning,
                    "No peer has sent the details yet. This torrent may have no active \
                     peers. You can keep waiting or cancel.",
                    |_| {},
                );
            }
            return;
        }
        _ => {}
    }
    if p.phase == Phase::Failed && p.total == 0 {
        return;
    }
    card(ui, |ui| {
        let color = state_color(ui, p.phase);
        if p.phase != Phase::Failed {
            ui.horizontal(|ui| {
                ui.label(bold(&p.status, 13.).color(color));
                if p.total > 0 {
                    ui.weak(percent(p));
                }
            });
        }
        if p.total > 0 {
            progress(ui, p.bytes as f32 / p.total as f32, color);
        }
        egui::Grid::new("facts")
            .num_columns(2)
            .spacing([16., 4.])
            .show(ui, |ui| {
                if p.total > 0 {
                    ui.weak("Downloaded");
                    ui.label(format!("{} of {}", size(p.bytes), size(p.total)));
                    ui.end_row();
                    ui.weak("Uploaded");
                    ui.label(size(p.uploaded));
                    ui.end_row();
                }
                ui.weak("Saved to");
                path_label(ui, &item.job.folder);
                ui.end_row();
            });
    });
}

impl Client {
    fn new(
        engine: Engine,
        store: Option<Store>,
        links: Vec<String>,
        incoming: mpsc::Receiver<Vec<String>>,
    ) -> Self {
        let mut client = Self {
            engine,
            page: Page::List,
            items: store.as_ref().map(Store::load).unwrap_or_default(),
            store,
            source: String::new(),
            waiting: VecDeque::new(),
            incoming,
            folder: default_folder(),
            seed: false,
            focus_source: true,
            limits: Limits::default(),
            choice: Choice::default(),
            adapters: Vec::new(),
            adapters_read: None,
            notice: String::new(),
            closing: Closing::No,
            focused: Arc::new(AtomicBool::new(true)),
            theme: egui::ThemePreference::Dark,
        };
        if client.items.is_empty() {
            client.page = Page::Add;
        }
        client.open(links);
        client
    }

    fn item(&mut self, id: u64) -> Option<&mut Item> {
        self.items.iter_mut().find(|i| i.id == id)
    }

    /// Offer links to the user. Nothing connects until they agree.
    fn open(&mut self, links: Vec<String>) {
        self.waiting
            .extend(links.into_iter().filter(|l| !l.is_empty()));
        // One that is being typed or reviewed stays.
        let busy = match self.page {
            Page::Add => !self.source.trim().is_empty(),
            Page::Item(id) => self
                .item(id)
                .is_some_and(|i| i.progress().phase == Phase::Review),
            _ => false,
        };
        if !busy {
            self.next_link();
        }
    }

    fn next_link(&mut self) {
        if let Some(link) = self.waiting.pop_front() {
            self.source = link;
            self.focus_source = false;
            self.page = Page::Add;
        }
    }

    fn start(&mut self, id: u64, ctx: &egui::Context) {
        let (engine, tell) = (self.engine.clone(), teller(ctx, &self.focused));
        if let Some(item) = self.item(id) {
            item.start(&engine, tell);
        }
    }

    /// Continue what was running when the app closed.
    fn go_on(&mut self, ctx: &egui::Context) {
        let ids: Vec<_> = self
            .items
            .iter()
            .filter(|i| i.should_go_on())
            .map(|i| i.id)
            .collect();
        for id in ids {
            self.start(id, ctx);
        }
    }

    fn add(&mut self, ctx: &egui::Context) {
        let id = self.items.iter().map(|i| i.id).max().unwrap_or(0) + 1;
        let job = Job {
            input: std::mem::take(&mut self.source),
            folder: self.folder.clone(),
            seed: self.seed,
            accepted: None,
            peer: None,
        };
        self.items.push(Item::new(id, job));
        self.start(id, ctx);
        self.page = Page::Item(id);
    }

    fn remove(&mut self, id: u64) {
        if let Some(at) = self.items.iter().position(|i| i.id == id) {
            self.items.remove(at).remove(self.store.as_ref());
        }
        if self.page == Page::Item(id) {
            self.page = Page::List;
        }
    }

    fn act(&mut self, id: u64, ask: Ask, ctx: &egui::Context) {
        let Some(item) = self.item(id) else { return };
        let phase = item.progress().phase;
        let send = |action| {
            if let Some(task) = &item.task {
                let _ = task.commands.send(action);
            }
        };
        match ask {
            Ask::Show => self.page = Page::Item(id),
            Ask::Pause => send(Action::Pause),
            Ask::Resume if phase == Phase::Paused => send(Action::Resume),
            Ask::Resume => self.start(id, ctx),
            Ask::Remove => self.remove(id),
            Ask::OpenFolder => {
                if item.job.folder.is_dir() {
                    open_folder(&item.job.folder);
                } else {
                    self.notice = "The folder is gone.".into();
                }
            }
        }
    }

    /// Keep the list and its copy on disk up to date.
    fn update(&mut self, last: bool) {
        for item in &mut self.items {
            if let Err(e) = item.sync(self.store.as_ref(), last) {
                self.notice = format!(
                    "The list could not be saved: {}",
                    safety::clean(&format!("{e:#}"))
                );
            }
        }
        // The same torrent twice would write to the same files.
        let twice = self.items.iter().find_map(|new| {
            let hash = new.hash.as_ref()?;
            let old = self.items.iter().find(|i| i.hash.as_ref() == Some(hash))?;
            (old.id != new.id).then_some((old.id, new.id))
        });
        if let Some((old, new)) = twice {
            let shown = self.page == Page::Item(new);
            self.remove_duplicate(new);
            if shown {
                self.page = Page::Item(old);
            }
            self.notice = "This torrent is already in your list.".into();
        }
    }

    fn remove_duplicate(&mut self, id: u64) {
        // Without the store: its files there belong to the other one.
        self.items.retain(|i| i.id != id);
    }

    /// Closing now would cut a download short.
    fn unfinished(&self) -> bool {
        self.items.iter().any(|i| {
            let p = i.progress();
            !p.finished && p.phase == Phase::Active
        })
    }

    /// Whether to go on closing. Asking to close again while the question is open is
    /// an answer too.
    fn may_close(&mut self) -> bool {
        if self.closing == Closing::No && self.unfinished() {
            self.closing = Closing::Asking;
            return false;
        }
        true
    }

    fn close_question(&mut self, ctx: &egui::Context) {
        if self.closing != Closing::Asking {
            return;
        }
        if !self.unfinished() {
            self.closing = Closing::No;
            return;
        }
        let frame = egui::Frame::popup(&ctx.global_style()).inner_margin(16);
        let modal = egui::Modal::new(egui::Id::unique("closing")).frame(frame);
        let shown = modal.show(ctx, |ui| {
            ui.set_width(340.);
            ui.label(bold("Close during a download?", 15.));
            ui.add_space(2.);
            ui.label("Downloads stop now and go on when you open Bear Torrent again.");
            ui.add_space(8.);
            ui.horizontal(|ui| {
                if ui.add(primary(ui, "Keep downloading")).clicked() {
                    self.closing = Closing::No;
                }
                if ui.button("Close").clicked() {
                    self.closing = Closing::Agreed;
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
        });
        if shown.should_close() && self.closing == Closing::Asking {
            self.closing = Closing::No;
        }
    }

    fn window(&mut self, ui: &mut egui::Ui) {
        let c = colors(ui);
        let dropped: Vec<_> = ui.ctx().input(|i| {
            let files = i.raw.dropped_files.iter();
            files.map(|f| f.path().display().to_string()).collect()
        });
        if !dropped.is_empty() {
            if self.page == Page::Add {
                self.source.clear();
            }
            self.open(dropped);
        }
        if let Page::Item(id) = self.page {
            if self.item(id).is_none() {
                self.page = Page::List;
            }
        }
        let before = self.page;
        egui::Panel::top("pages")
            .exact_size(40.)
            .frame(bar(ui).inner_margin(egui::Margin {
                right: 12,
                ..egui::Margin::ZERO
            }))
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.;
                    let list = match self.items.len() {
                        0 => "Downloads".into(),
                        n => format!("Downloads ({n})"),
                    };
                    for (page, name) in [
                        (Page::List, &*list),
                        (Page::Add, "Add"),
                        (Page::Settings, "Settings"),
                    ] {
                        let part = page == Page::List && matches!(self.page, Page::Item(_));
                        if tab(ui, name, self.page == page || part).clicked() {
                            self.page = page;
                        }
                    }
                    let right = egui::Layout::right_to_left(egui::Align::Center);
                    ui.with_layout(right, |ui| self.theme_menu(ui));
                });
            });
        self.status_bar(ui);
        let page = self.page;
        let mut submit = false;
        if !matches!(page, Page::List | Page::Settings) {
            let frame = egui::Frame::new()
                .fill(c.window)
                .inner_margin(egui::Margin::symmetric(12, 0));
            egui::Panel::bottom("actions")
                .exact_size(46.)
                .show_separator_line(false)
                .frame(frame)
                .show(ui, |ui| {
                    ui.horizontal_centered(|ui| match page {
                        Page::Item(id) => self.item_buttons(ui, id),
                        _ => {
                            let ready = !self.source.trim().is_empty();
                            let button = primary(ui, "Review torrent");
                            submit = ui.add_enabled(ready, button).clicked();
                            if !self.waiting.is_empty() {
                                if ui.button("Skip").clicked() {
                                    self.next_link();
                                }
                                ui.weak(format!("{} more waiting", self.waiting.len()));
                            }
                        }
                    });
                });
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(c.window).inner_margin(12))
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt(format!("{page:?}"))
                    .auto_shrink(false)
                    .show(ui, |ui| {
                        if !self.notice.is_empty() {
                            banner(ui, Tone::Warning, &self.notice, |_| {});
                        }
                        self.no_network(ui);
                        match page {
                            Page::List => self.list_page(ui),
                            Page::Add => submit |= self.form(ui),
                            Page::Item(id) => self.item_page(ui, id),
                            Page::Settings => self.settings(ui),
                        }
                    });
            });
        if submit && !self.source.trim().is_empty() {
            self.add(ui.ctx());
        }
        if self.page != before {
            self.notice.clear();
        }
        let running = |i: &Item| !i.progress().phase.ended();
        if self.items.iter().any(running) || page == Page::Settings {
            ui.ctx().request_repaint_after(Duration::from_millis(300));
        }
        // The VPN can come and go while nothing else changes.
        ui.ctx().request_repaint_after(Duration::from_secs(2));
        self.close_question(ui.ctx());
    }

    /// Say why nothing downloads while the chosen network is off.
    fn no_network(&mut self, ui: &mut egui::Ui) {
        let text = match &*self.engine.network().borrow() {
            Network::Missing(None) => "No VPN is connected, so nothing can download. \
                 Bear Torrent only downloads through a VPN, to keep your IP address \
                 private. Connect your VPN, and transfers start by themselves."
                .into(),
            Network::Missing(Some(name)) => format!(
                "“{}” is not connected, so nothing can download. You chose to use only \
                 this connection. Transfers start by themselves when it is back.",
                safety::clean(name)
            ),
            _ => return,
        };
        let settings = self.page == Page::Settings;
        banner(ui, Tone::Warning, &text, |ui| {
            if !settings && ui.button("Change in Settings").clicked() {
                self.page = Page::Settings;
            }
        });
        ui.add_space(4.);
    }

    fn status_bar(&mut self, ui: &mut egui::Ui) {
        let c = colors(ui);
        let shown = match self.page {
            Page::Item(id) => self.item(id).map(|i| i.progress()),
            _ => None,
        };
        let text = match (&shown, &*self.engine.network().borrow()) {
            (Some(p), _) if !p.rates.is_empty() => p.rates.clone(),
            (_, Network::Any) => {
                "Peers can see your IP address. Pieces may upload while downloading.".into()
            }
            (_, Network::Only(a)) => {
                format!("Connecting only through “{}”.", safety::clean(&a.name))
            }
            (_, Network::Missing(None)) => "Waiting for a VPN. Nothing connects.".into(),
            (_, Network::Missing(Some(name))) => {
                format!("Waiting for “{}”. Nothing connects.", safety::clean(name))
            }
        };
        let state = match &*self.engine.network().borrow() {
            Network::Only(a) if a.vpn => Some(("VPN on", c.pass)),
            Network::Missing(None) => Some(("VPN off", c.warn)),
            Network::Missing(_) => Some(("not connected", c.warn)),
            Network::Any => Some(("any network", c.muted)),
            Network::Only(_) => None,
        };
        egui::Panel::bottom("status")
            .exact_size(32.)
            .frame(bar(ui))
            .show(ui, |ui| {
                let right = egui::Layout::right_to_left(egui::Align::Center);
                ui.with_layout(right, |ui| {
                    if let Some((text, color)) = state {
                        pill(ui, text, color);
                    }
                    match shown.map(|p| p.phase) {
                        Some(Phase::Complete) => pill(ui, "✓ complete", c.pass),
                        Some(Phase::Failed) => pill(ui, "✗ failed", c.fail),
                        _ => {}
                    }
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.add(egui::Label::new(RichText::new(text).size(12.)).truncate());
                    });
                });
            });
    }

    fn theme_menu(&mut self, ui: &mut egui::Ui) {
        use egui::ThemePreference::{Dark, Light, System};
        ui.menu_button("Theme ▼", |ui| {
            for (choice, name) in [(System, "Same as system"), (Light, "Light"), (Dark, "Dark")] {
                if ui.radio_value(&mut self.theme, choice, name).clicked() {
                    ui.ctx().set_theme(choice);
                    ui.close();
                }
            }
        });
    }

    fn list_page(&mut self, ui: &mut egui::Ui) {
        if self.items.is_empty() {
            card(ui, |ui| {
                ui.label("Nothing here yet.");
                ui.weak("Open a magnet link in your browser, or add a torrent.");
                ui.add_space(6.);
                if ui.add(primary(ui, "Add a torrent")).clicked() {
                    self.page = Page::Add;
                    self.focus_source = true;
                }
            });
            return;
        }
        let mut asked = None;
        // The newest first.
        for item in self.items.iter().rev() {
            if let Some(ask) = list_row(ui, item) {
                asked = Some((item.id, ask));
            }
        }
        if let Some((id, ask)) = asked {
            self.act(id, ask, ui.ctx());
        }
    }

    fn item_page(&mut self, ui: &mut egui::Ui, id: u64) {
        let Some(item) = self.item(id) else { return };
        let p = item.progress();
        let Some(plan) = p.review.as_ref().filter(|_| p.phase == Phase::Review) else {
            details(ui, item, &p);
            return;
        };
        ui.add(egui::Label::new(RichText::new(&p.title).heading()).truncate())
            .on_hover_text(&p.title);
        review_panel(
            ui,
            plan,
            &item.job.folder,
            &mut item.overwrite,
            &mut item.skipped,
        );
    }

    fn item_buttons(&mut self, ui: &mut egui::Ui, id: u64) {
        let Some(item) = self.item(id) else { return };
        let p = item.progress();
        match p.phase {
            Phase::Finding | Phase::Review => {
                if let (Phase::Review, Some(plan)) = (p.phase, &p.review) {
                    let choice = plan.choice(&item.skipped);
                    let fits = choice.files > 0 && plan.most.is_none_or(|n| choice.files <= n);
                    let existing = choice.existing > 0;
                    let text = if existing {
                        "Resume download"
                    } else {
                        "Start download"
                    };
                    let ready = fits && (!existing || item.overwrite);
                    if ui.add_enabled(ready, primary(ui, text)).clicked() {
                        if let Some(task) = &item.task {
                            let _ = task.commands.send(Action::Begin(item.skipped.clone()));
                        }
                        self.page = Page::List;
                        self.next_link();
                        return;
                    }
                }
                // Back to the form, for example to choose another folder.
                if ui.button("Cancel").clicked() {
                    let input = item.job.input.clone();
                    self.remove(id);
                    self.source = input;
                    self.page = Page::Add;
                }
            }
            _ => {
                let mut ask = main_button(ui, &p);
                if p.phase != Phase::Complete && ui.button("Open folder").clicked() {
                    ask = Some(Ask::OpenFolder);
                }
                let remove = ui.button("Remove from list");
                if remove.on_hover_text("The files are kept.").clicked() {
                    ask = Some(Ask::Remove);
                }
                if let Some(ask) = ask {
                    self.act(id, ask, ui.ctx());
                }
            }
        }
    }

    /// The page for a new torrent. Returns true when Enter submits it.
    fn form(&mut self, ui: &mut egui::Ui) -> bool {
        let mut submit = false;
        // The button goes first from the right so that the field fills the rest.
        let row = |ui: &mut egui::Ui, text: &str, add: &mut dyn FnMut(&mut egui::Ui)| {
            let size = egui::vec2(ui.available_width(), 28.);
            let right = egui::Layout::right_to_left(egui::Align::Center);
            ui.allocate_ui_with_layout(size, right, |ui| {
                let button = egui::Button::new(text).min_size(egui::vec2(82., 26.));
                let clicked = ui.add(button).clicked();
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), add);
                clicked
            })
            .inner
        };
        heading(ui, "Torrent");
        card(ui, |ui| {
            let browse = row(ui, "Browse…", &mut |ui| {
                let edit = ui.add(
                    egui::TextEdit::singleline(&mut self.source)
                        .font(egui::TextStyle::Monospace)
                        .hint_text("Magnet link or .torrent file")
                        .margin(egui::vec2(6., 5.))
                        .desired_width(f32::INFINITY),
                );
                if std::mem::take(&mut self.focus_source) {
                    edit.request_focus();
                }
                submit = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            });
            if browse {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("Torrent", &["torrent"])
                    .pick_file()
                {
                    self.source = path.display().to_string();
                }
            }
            ui.weak("Paste a link, or drop .torrent files onto this window.");
        });
        ui.add_space(4.);
        heading(ui, "Save to");
        card(ui, |ui| {
            if row(ui, "Change…", &mut |ui| path_label(ui, &self.folder)) {
                if let Some(path) = rfd::FileDialog::new().pick_folder() {
                    self.folder = path;
                }
            }
            ui.checkbox(&mut self.seed, "Keep seeding after completion");
        });
        submit
    }

    fn settings(&mut self, ui: &mut egui::Ui) {
        heading(ui, "Speed limits");
        card(ui, |ui| {
            if limits_row(ui, &mut self.limits) {
                self.engine.set_limits(self.limits);
            }
            ui.weak("For all transfers together.");
        });
        ui.add_space(4.);
        heading(ui, "Network");
        let old = self
            .adapters_read
            .is_none_or(|t| t.elapsed() > Duration::from_secs(2));
        if old {
            self.adapters = network::adapters();
            self.adapters_read = Some(Instant::now());
        }
        let before = self.choice.clone();
        card(ui, |ui| {
            let name = |choice: &Choice| match choice {
                Choice::Vpn => "Only a VPN".into(),
                Choice::Any => "Any network, even without a VPN".into(),
                Choice::Adapter(name) => match self.adapters.iter().find(|a| a.name == *name) {
                    Some(a) => format!("Only {} · {}", safety::clean(&a.name), a.ip),
                    None => format!("Only {} · not connected", safety::clean(name)),
                },
            };
            let mut offered = vec![Choice::Vpn];
            let adapters = self.adapters.iter();
            offered.extend(adapters.map(|a| Choice::Adapter(a.name.clone())));
            if !offered.contains(&before) && before != Choice::Any {
                offered.push(before.clone());
            }
            offered.push(Choice::Any);
            ui.horizontal(|ui| {
                let label = ui.label("Connect through");
                egui::ComboBox::from_id_salt("network")
                    .selected_text(name(&before))
                    .width(260.)
                    .show_ui(ui, |ui| {
                        for choice in offered {
                            let text = name(&choice);
                            ui.selectable_value(&mut self.choice, choice, text);
                        }
                    })
                    .response
                    .labelled_by(label.id);
            });
            ui.weak(match self.choice {
                Choice::Vpn => {
                    "Transfers never use your normal connection, and wait while the VPN is \
                     off. If your VPN is on but not found, choose it by name."
                }
                Choice::Adapter(_) => {
                    "Transfers never use another connection, and wait while this one is off."
                }
                Choice::Any => {
                    "Without a VPN, peers and trackers see the IP address of your own \
                     connection."
                }
            });
            if self.choice != Choice::Any {
                ui.weak("The names of trackers are looked up as your system is set up.");
            }
        });
        if self.choice != before {
            self.engine.choose(self.choice.clone());
        }
        ui.add_space(4.);
        ui.weak(concat!(
            "Bear Torrent ",
            env!("CARGO_PKG_VERSION"),
            " · Free software under the GNU GPL, version 3, without any warranty"
        ));
    }
}

impl eframe::App for Client {
    /// Runs even while the window is minimized.
    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        let (close, focused) = ctx.input(|i| {
            let window = i.viewport();
            (window.close_requested(), window.focused != Some(false))
        });
        self.focused.store(focused, Ordering::Relaxed);
        let show = || {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        };
        while let Ok(links) = self.incoming.try_recv() {
            self.open(links);
            show();
        }
        if close && !self.may_close() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            // Closed from the taskbar, the question would not be seen.
            show();
        }
        self.update(false);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        self.window(ui);
    }

    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.update(true);
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        if let Some(folder) = self.folder.to_str() {
            storage.set_string("folder", folder.into());
        }
        storage.set_string("seed", self.seed.to_string());
        for (key, limit) in [("down", self.limits.down), ("up", self.limits.up)] {
            storage.set_string(key, limit.map_or(0, NonZeroU32::get).to_string());
        }
        storage.set_string("network", self.choice.save());
        let theme = match self.theme {
            egui::ThemePreference::System => "system",
            egui::ThemePreference::Light => "light",
            egui::ThemePreference::Dark => "dark",
        };
        storage.set_string("theme", theme.into());
    }

    fn persist_egui_memory(&self) -> bool {
        false
    }
}

fn main() -> eframe::Result {
    let links: Vec<_> = std::env::args_os()
        .skip(1)
        .map(|arg| instance::absolute(&arg.to_string_lossy()))
        .collect();
    let data = eframe::storage_dir(APP_ID);
    let owner = match &data {
        Some(folder) => match instance::start(folder, &links, Duration::from_secs(4)) {
            instance::Start::First(owner) => owner,
            instance::Start::Passed => return Ok(()),
            instance::Start::Stuck => {
                rfd::MessageDialog::new()
                    .set_title("Bear Torrent")
                    .set_description("Bear Torrent is already open but does not answer. Close it, then try again.")
                    .show();
                return Ok(());
            }
        },
        None => None,
    };
    let runtime = tokio::runtime::Runtime::new().expect("Could not start worker threads");
    let _entered = runtime.enter();
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/bear-torrent.png"))
        .expect("The bundled icon is valid");
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_app_id(APP_ID)
            .with_icon(icon)
            .with_inner_size([640., 480.])
            .with_min_inner_size([460., 380.]),
        persist_window: false,
        ..Default::default()
    };
    let (tell, incoming) = mpsc::channel();
    #[cfg(target_os = "macos")]
    let from_macos = tell.clone();
    let create = move |cc: &eframe::CreationContext| -> Result<Box<dyn eframe::App>, _> {
        let saved = |key| cc.storage.and_then(|s| s.get_string(key));
        let theme = match saved("theme").as_deref() {
            Some("light") => egui::ThemePreference::Light,
            Some("system") => egui::ThemePreference::System,
            _ => egui::ThemePreference::Dark,
        };
        theme::install(&cc.egui_ctx);
        cc.egui_ctx.set_theme(theme);
        let limits = Limits {
            down: saved_speed(saved("down")),
            up: saved_speed(saved("up")),
        };
        let choice = Choice::load(saved("network"));
        let store = data.and_then(|d| Store::new(d.join("transfers")).ok());
        // Without the lock another window may be using the list.
        let store = store.filter(|_| owner.is_some());
        let engine = Engine::new(limits, choice.clone(), false);
        let mut client = Client::new(engine, store, links, incoming);
        client.theme = theme;
        client.limits = limits;
        client.choice = choice;
        client.seed = saved("seed").is_some_and(|s| s == "true");
        // Keep the default if the saved folder is gone, such as an unplugged drive.
        if let Some(folder) = saved("folder").map(PathBuf::from).filter(|p| p.is_dir()) {
            client.folder = folder;
        }
        client.go_on(&cc.egui_ctx);
        if let Some(owner) = owner {
            let ctx = cc.egui_ctx.clone();
            owner.watch(move |links| {
                let sent = tell.send(links).is_ok();
                ctx.request_repaint();
                sent
            });
        }
        Ok(Box::new(client))
    };
    #[cfg(not(target_os = "macos"))]
    return eframe::run_native("Bear Torrent", options, Box::new(create));
    #[cfg(target_os = "macos")]
    {
        let events =
            winit::event_loop::EventLoop::<eframe::UserEvent>::with_user_event().build()?;
        macos::on_open(move |links| {
            let _ = from_macos.send(links);
        });
        let mut app = eframe::create_native("Bear Torrent", options, Box::new(create), &events);
        events.run_app(&mut app)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn client(store: Option<Store>, links: &[&str]) -> Client {
        let engine = Engine::new(Limits::default(), Choice::Any, true);
        let links = links.iter().map(|l| l.to_string()).collect();
        Client::new(engine, store, links, mpsc::channel().1)
    }

    fn draw(client: &mut Client) {
        let ctx = egui::Context::default();
        theme::install(&ctx);
        let mut output = ctx.run_ui(Default::default(), |ui| client.window(ui));
        output.textures_delta.clear();
        assert!(!output.shapes.is_empty());
    }

    #[tokio::test]
    async fn closing_asks_only_during_a_download() {
        let mut client = client(None, &[]);
        assert!(client.may_close());
        for (phase, finished, asks) in [
            (Phase::Finding, false, false),
            (Phase::Review, false, false),
            (Phase::Active, false, true),
            (Phase::Paused, false, false), // It stays paused after a restart.
            (Phase::Active, true, false),  // Seeding
            (Phase::Complete, true, false),
            (Phase::Failed, false, false),
        ] {
            client.items = vec![
                Item::fake(1, Phase::Complete, true),
                Item::fake(2, phase, finished),
            ];
            client.closing = Closing::No;
            assert_eq!(client.may_close(), !asks, "{phase:?}");
            // Asking a second time closes.
            assert!(client.may_close());
        }
    }

    #[tokio::test]
    async fn opening_a_link_requires_confirmation() {
        let mut client = client(None, &["magnet:?xt=a", "", "b.torrent"]);
        draw(&mut client);
        assert!(client.items.is_empty());
        assert_eq!((client.page, &*client.source), (Page::Add, "magnet:?xt=a"));
        // Another link waits its turn.
        client.open(vec!["c.torrent".into()]);
        assert_eq!(client.source, "magnet:?xt=a");
        assert_eq!(client.waiting, ["b.torrent", "c.torrent"]);
        client.next_link();
        assert_eq!(client.source, "b.torrent");
        // An empty one only shows the window.
        client.source.clear();
        client.waiting.clear();
        client.page = Page::List;
        client.open(vec![]);
        assert_eq!(client.page, Page::List);
    }

    #[tokio::test]
    async fn every_page_and_state_can_be_shown() {
        let mut client = client(None, &[]);
        use Phase::*;
        let phases = [Finding, Review, Active, Paused, Complete, Stopped, Failed];
        for (id, phase) in (1..).zip(phases) {
            client.items.push(Item::fake(id, phase, false));
        }
        let items = (1..=7).map(Page::Item);
        for page in [Page::List, Page::Add, Page::Settings]
            .into_iter()
            .chain(items)
        {
            client.page = page;
            draw(&mut client);
            assert_eq!(client.page, page);
        }
        client.page = Page::Item(99);
        draw(&mut client);
        assert_eq!(client.page, Page::List);
    }

    #[tokio::test]
    async fn the_same_torrent_is_not_added_twice() {
        let dir = tempfile::tempdir().unwrap();
        let mut client = client(Some(Store::new(dir.path().into()).unwrap()), &[]);
        client.items = vec![Item::fake(1, Phase::Active, false)];
        client.update(false);
        let mut again = Item::fake(1, Phase::Review, false);
        again.id = 2;
        client.items.push(again);
        client.page = Page::Item(2);
        client.update(false);
        assert_eq!((client.items.len(), client.page), (1, Page::Item(1)));
        assert!(client.notice.contains("already"));
        // The first one is still saved.
        let store = Store::new(dir.path().into()).unwrap();
        assert_eq!(store.load().len(), 1);
        client.act(1, Ask::Remove, &egui::Context::default());
        assert!(client.items.is_empty() && store.load().is_empty());
        assert_eq!(client.page, Page::List);
    }
}
