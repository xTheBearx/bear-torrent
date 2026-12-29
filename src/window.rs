//! The window: its menus and bars, the form for a new torrent, and what the commands do.

use crate::{
    controls::*,
    downloads::{self, Ask, Offers, Table},
    engine::{Engine, Limits},
    list::{Item, Store},
    network::{Choice, Network},
    notify, safety,
    settings::{self, Settings, Values},
    system,
    theme::*,
    transfer::{Action, Job, News, Phase},
    widgets::{open_folder, path_label, review_panel, saved_speed},
};
use eframe::egui::{self, Key, KeyboardShortcut, Modifiers, RichText, ThemePreference};
use std::{
    collections::{HashMap, VecDeque},
    num::NonZeroU32,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    time::Duration,
};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Page {
    List,
    Add,
    /// One transfer: its review, then its details.
    Item(u64),
}

/// What lies over the window.
#[derive(Default)]
enum Dialog {
    #[default]
    None,
    Settings(Box<Settings>),
    Help,
    About,
}

/// Everything in the menus.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Command {
    OpenFile,
    AddLink,
    Quit,
    Do(Ask),
    /// Pause or resume.
    Run,
    SelectAll,
    Filter,
    Downloads,
    Add,
    Back,
    Theme(ThemePreference),
    Larger,
    Smaller,
    Normal,
    Settings(settings::Page),
    Help,
    About,
}

impl Command {
    fn keys(self) -> Option<KeyboardShortcut> {
        use egui::gui_zoom::kb_shortcuts as zoom;
        let ctrl = |key| Some(KeyboardShortcut::new(Modifiers::COMMAND, key));
        let only = |key| Some(KeyboardShortcut::new(Modifiers::NONE, key));
        match self {
            Self::OpenFile => ctrl(Key::O),
            Self::AddLink => ctrl(Key::L),
            Self::Quit => ctrl(Key::Q),
            Self::SelectAll => ctrl(Key::A),
            Self::Filter => ctrl(Key::F),
            Self::Downloads => ctrl(Key::Num1),
            Self::Add => ctrl(Key::Num2),
            Self::Back => Some(KeyboardShortcut::new(Modifiers::ALT, Key::ArrowLeft)),
            Self::Settings(settings::Page::Network) => ctrl(Key::Comma),
            Self::Help => only(Key::F1),
            Self::Do(Ask::Show) => only(Key::Enter),
            Self::Do(Ask::Remove) => only(Key::Delete),
            Self::Run => only(Key::Space),
            // The window toolkit acts on these three itself.
            Self::Larger => Some(zoom::ZOOM_IN),
            Self::Smaller => Some(zoom::ZOOM_OUT),
            Self::Normal => Some(zoom::ZOOM_RESET),
            _ => None,
        }
    }
}

pub struct Client {
    engine: Engine,
    pub page: Page,
    pub items: Vec<Item>,
    table: Table,
    store: Option<Store>,
    pub source: String,
    /// Links that arrived while another was being added.
    waiting: VecDeque<String>,
    /// Links from later starts and from macOS.
    incoming: mpsc::Receiver<Vec<String>>,
    folder: PathBuf,
    seed: bool,
    /// Give the keyboard to the field for a link, or to the filter.
    focus_source: bool,
    focus_filter: bool,
    limits: Limits,
    /// What transfers may connect through.
    choice: Choice,
    dialog: Dialog,
    /// Something to say once, at the top of the page.
    notice: String,
    closing: Closing,
    /// The user is looking at this window.
    focused: Arc<AtomicBool>,
    theme: ThemePreference,
    zoom: f32,
}

/// Closing the window interrupts downloads, so ask first.
#[derive(Default, Clone, Copy, PartialEq, Debug)]
enum Closing {
    #[default]
    No,
    Asking,
    Agreed,
}

/// What stays from one start to the next, besides the list.
pub struct Saved {
    pub limits: Limits,
    pub choice: Choice,
    theme: ThemePreference,
    seed: bool,
    folder: Option<PathBuf>,
    zoom: f32,
}

impl Saved {
    pub fn load(storage: Option<&dyn eframe::Storage>) -> Self {
        let saved = |key| storage.and_then(|s| s.get_string(key));
        let zoom = saved("zoom").and_then(|z| z.parse().ok()).unwrap_or(1.);
        Self {
            limits: Limits {
                down: saved_speed(saved("down")),
                up: saved_speed(saved("up")),
            },
            choice: Choice::load(saved("network")),
            theme: match saved("theme").as_deref() {
                Some("light") => ThemePreference::Light,
                Some("system") => ThemePreference::System,
                _ => ThemePreference::Dark,
            },
            seed: saved("seed").is_some_and(|s| s == "true"),
            // Keep the default if the saved folder is gone, such as an unplugged drive.
            folder: saved("folder").map(PathBuf::from).filter(|p| p.is_dir()),
            zoom: if (0.5..=3.).contains(&zoom) { zoom } else { 1. },
        }
    }
}

fn default_folder() -> PathBuf {
    system::downloads()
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

/// Resolve each torrent once, before any transfer can write its saved record.
/// An accepted transfer wins over a pending review regardless of arrival order.
/// Resolve redirects after the pass so even three matching rows have one owner.
fn duplicates<K: Copy + Eq + std::hash::Hash>(
    rows: impl Iterator<Item = (K, u64, bool)>,
) -> HashMap<u64, u64> {
    let mut owners: HashMap<K, (u64, bool)> = HashMap::new();
    let mut replaced = Vec::new();
    for (hash, id, started) in rows {
        owners
            .entry(hash)
            .and_modify(|owner| {
                let duplicate = if started && !owner.1 {
                    std::mem::replace(owner, (id, started)).0
                } else {
                    id
                };
                replaced.push((duplicate, hash));
            })
            .or_insert((id, started));
    }
    replaced
        .into_iter()
        .map(|(id, hash)| (id, owners[&hash].0))
        .collect()
}

fn review_block(
    choice: &crate::transfer::Choice,
    most: Option<usize>,
    overwrite: bool,
) -> Option<&'static str> {
    if choice.files == 0 {
        Some("Choose at least one file.")
    } else if choice.conflicts > 0 {
        Some("Deselect files with conflicts or choose another folder.")
    } else if most.is_some_and(|n| choice.files > n) {
        Some("These are too many files for this system.")
    } else if choice.existing > 0 && !overwrite {
        Some("Say first that the files here are from this torrent.")
    } else {
        None
    }
}

impl Client {
    pub fn new(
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
            focus_filter: false,
            table: Table::default(),
            dialog: Dialog::None,
            limits: Limits::default(),
            choice: Choice::default(),
            notice: String::new(),
            closing: Closing::No,
            focused: Arc::new(AtomicBool::new(true)),
            theme: ThemePreference::Dark,
            zoom: 1.,
        };
        if client.items.is_empty() {
            client.page = Page::Add;
        }
        client.open(links);
        client
    }

    /// Take over what was saved.
    pub fn restore(&mut self, saved: Saved, ctx: &egui::Context) {
        self.limits = saved.limits;
        self.choice = saved.choice;
        self.theme = saved.theme;
        self.seed = saved.seed;
        self.folder = saved.folder.unwrap_or_else(default_folder);
        ctx.set_theme(self.theme);
        ctx.set_zoom_factor(saved.zoom);
        self.go_on(ctx);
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
        self.table.select(id);
        self.start(id, ctx);
        self.page = Page::Item(id);
    }

    fn remove(&mut self, id: u64) {
        if let Some(at) = self.items.iter().position(|i| i.id == id) {
            if let Err(error) = self.items.remove(at).remove(self.store.as_ref()) {
                self.notice = format!("Could not remove the saved transfer. {error}");
            }
        }
        if self.page == Page::Item(id) {
            self.page = Page::List;
        }
    }

    fn act(&mut self, id: u64, ask: Ask, ctx: &egui::Context) {
        let Some(item) = self.item(id) else { return };
        let progress = item.progress();
        let phase = progress.phase;
        let send = |action| {
            if let Some(task) = &item.task {
                let _ = task.commands.send(action);
            }
        };
        match ask {
            Ask::Show => self.page = Page::Item(id),
            Ask::Pause if downloads::can_pause(&progress) => send(Action::Pause),
            Ask::Resume if phase == Phase::Paused => send(Action::Resume),
            Ask::Resume if matches!(phase, Phase::Stopped | Phase::Failed) => self.start(id, ctx),
            Ask::Pause | Ask::Resume => {}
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

    /// The downloads that commands are about.
    fn chosen(&self) -> impl Iterator<Item = &Item> {
        let selected = self.table.selection();
        self.items.iter().filter(move |item| match self.page {
            Page::Item(id) => item.id == id,
            Page::List => selected(item),
            Page::Add => false,
        })
    }

    fn offers(&self) -> Offers {
        Offers::new(self.chosen())
    }

    fn act_on_chosen(&mut self, ask: Ask, ctx: &egui::Context) {
        let mut chosen: Vec<_> = self.chosen().map(|item| item.id).collect();
        // One page and one folder are enough.
        if matches!(ask, Ask::Show | Ask::OpenFolder) {
            chosen.truncate(1);
        }
        for id in chosen {
            self.act(id, ask, ctx);
        }
    }

    /// Why a command cannot be used now.
    fn can(&self, command: Command) -> Result<(), &'static str> {
        let list = self.page == Page::List;
        match command {
            Command::Do(Ask::Show) if !list => Err("Its details are shown."),
            Command::Do(_) => self.offers().any,
            Command::Run => self.offers().run.2,
            Command::SelectAll | Command::Filter if !list => Err("Show the downloads first."),
            Command::Back if list => Err("This is the first page."),
            _ => Ok(()),
        }
    }

    fn run(&mut self, command: Command, ctx: &egui::Context) {
        if self.can(command).is_err() {
            return;
        }
        match command {
            Command::OpenFile => {
                self.page = Page::Add;
                self.browse();
            }
            Command::AddLink | Command::Add => {
                self.page = Page::Add;
                self.focus_source = true;
            }
            Command::Quit => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            Command::Do(ask) => self.act_on_chosen(ask, ctx),
            Command::Run => self.act_on_chosen(self.offers().run.0, ctx),
            Command::SelectAll => self.table.select_all(&self.items),
            Command::Filter => self.focus_filter = true,
            Command::Downloads | Command::Back => self.page = Page::List,
            Command::Theme(theme) => self.set_theme(theme, ctx),
            Command::Larger => egui::gui_zoom::zoom_in(ctx),
            Command::Smaller => egui::gui_zoom::zoom_out(ctx),
            Command::Normal => ctx.set_zoom_factor(1.),
            Command::Settings(page) => {
                let values = Values {
                    limits: self.limits,
                    choice: self.choice.clone(),
                    theme: self.theme,
                };
                self.dialog = Dialog::Settings(Box::new(Settings::new(values, page)));
            }
            Command::Help => self.dialog = Dialog::Help,
            Command::About => self.dialog = Dialog::About,
        }
    }

    fn set_theme(&mut self, theme: ThemePreference, ctx: &egui::Context) {
        self.theme = theme;
        ctx.set_theme(theme);
    }

    fn apply(&mut self, values: Values, ctx: &egui::Context) {
        if values.limits != self.limits {
            self.limits = values.limits;
            self.engine.set_limits(self.limits);
        }
        if values.choice != self.choice {
            self.choice = values.choice;
            self.engine.choose(self.choice.clone());
        }
        self.set_theme(values.theme, ctx);
    }

    fn browse(&mut self) {
        let dialog = rfd::FileDialog::new().add_filter("Torrent", &["torrent"]);
        if let Some(path) = dialog.pick_file() {
            self.source = path.display().to_string();
        }
    }

    /// Keep the list and its copy on disk up to date.
    fn update(&mut self, last: bool) {
        let replaced = duplicates(self.items.iter_mut().filter_map(|item| {
            let started = item.observe();
            Some((item.hash.as_deref()?, item.id, started))
        }));
        if !replaced.is_empty() {
            // Dropping a duplicate must never remove the owner's saved files.
            self.items.retain(|item| !replaced.contains_key(&item.id));
            if let Page::Item(id) = self.page {
                if let Some(&owner) = replaced.get(&id) {
                    self.table.select(owner);
                    self.page = Page::Item(owner);
                }
            }
            self.notice = "This torrent is already in your list.".into();
        }
        for item in self.items.iter_mut().filter(|item| item.hash.is_some()) {
            if let Err(e) = item.sync(self.store.as_ref(), last) {
                self.notice = format!(
                    "The list could not be saved: {}",
                    safety::clean(&format!("{e:#}"))
                );
            }
        }
        if last {
            if let Some(store) = &self.store {
                if let Err(error) = store.flush() {
                    self.notice = format!("The list could not be saved. {error}");
                }
            }
        }
    }

    /// This warning stays visible across page changes, including after Remove.
    fn list_warning(&self) -> Option<String> {
        match &self.store {
            None => Some("The download list is unavailable. Changes will not be saved when you close Bear Torrent.".into()),
            Some(store) => store.warning().map(|error| format!(
                "List changes are waiting to be saved. Bear Torrent will retry. {}",
                safety::clean(&error)
            )),
        }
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
        let open = dialog(ctx, "closing", 360., |ui| {
            ui.label(bold("Close during a download?", BODY));
            if self.list_warning().is_some() {
                ui.label("The list could not be saved. Downloads may not resume as expected.");
            } else {
                ui.label("Downloads stop now and go on when you open Bear Torrent again.");
            }
            ui.add_space(6.);
            let clicked = dialog_buttons(ui, &[("Stop and close", true), ("Cancel", true)]);
            if clicked == Some(0) || enter(ui, None) {
                self.closing = Closing::Agreed;
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            } else if clicked == Some(1) {
                self.closing = Closing::No;
            }
        });
        if !open && self.closing == Closing::Asking {
            self.closing = Closing::No;
        }
    }

    fn dialogs(&mut self, ctx: &egui::Context) {
        let close = match &mut self.dialog {
            Dialog::None => return,
            Dialog::Settings(settings) => {
                let result = settings.show(ctx);
                if let Some(values) = result.apply {
                    self.apply(values, ctx);
                }
                result.close
            }
            Dialog::Help => help(ctx),
            Dialog::About => about(ctx),
        };
        if close {
            self.dialog = Dialog::None;
        }
    }

    /// The keys of every command, and Esc.
    fn shortcuts(&mut self, ui: &egui::Ui) {
        let ctx = ui.ctx();
        let menu = egui::Popup::is_any_open(ctx);
        if !matches!(self.dialog, Dialog::None) || self.closing != Closing::No || menu {
            return;
        }
        // Keys that also do something in a field or on a button.
        let focus = ctx.memory(|m| m.focused());
        let free = focus.is_none() || focus == Some(table_id());
        let mut commands = vec![
            Command::OpenFile,
            Command::AddLink,
            Command::Quit,
            Command::Filter,
            Command::Downloads,
            Command::Add,
            Command::Back,
            Command::Settings(settings::Page::Network),
            Command::Help,
        ];
        if free {
            commands.extend([Command::SelectAll, Command::Run]);
            commands.extend([Command::Do(Ask::Show), Command::Do(Ask::Remove)]);
        }
        for command in commands {
            let keys = command.keys();
            if keys.is_some_and(|k| ctx.input_mut(|i| i.consume_shortcut(&k))) {
                self.run(command, ctx);
            }
        }
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            if focus == Some(filter_id()) && !self.table.filter.is_empty() {
                self.table.filter.clear();
                self.focus_filter = true;
            } else if free {
                self.page = Page::List;
            }
        }
        // Ctrl and the wheel.
        let zoom = ctx.input(|i| i.zoom_delta());
        if zoom != 1. {
            ctx.set_zoom_factor((ctx.zoom_factor() * zoom).clamp(0.5, 3.));
        }
    }

    fn menu_bar(&mut self, ui: &mut egui::Ui) {
        let mut chosen = None;
        let mut row = |ui: &mut egui::Ui, command: Command, name: &str, on: bool| {
            let keys = command.keys();
            let keys = keys.map(|k| ui.ctx().format_shortcut(&k));
            let can = self.can(command).is_ok();
            if menu_row(ui, can, on, name, &keys.unwrap_or_default()) {
                chosen = Some(command);
            }
        };
        egui::MenuBar::new().ui(ui, |ui| {
            let p = colors(ui);
            ui.spacing_mut().item_spacing.x = 0.;
            ui.spacing_mut().button_padding = egui::vec2(8., 3.);
            let w = &mut ui.visuals_mut().widgets;
            for state in [&mut w.hovered, &mut w.active, &mut w.open] {
                state.weak_bg_fill = p.selection;
                state.fg_stroke.color = p.on_selection;
                state.corner_radius = egui::CornerRadius::ZERO;
            }
            menu(ui, "File", |ui| {
                row(ui, Command::OpenFile, "Open torrent file…", false);
                row(ui, Command::AddLink, "Add magnet link…", false);
                menu_line(ui);
                row(ui, Command::Quit, "Quit", false);
            });
            menu(ui, "Download", |ui| {
                row(ui, Command::Do(Ask::Show), "Show details", false);
                row(ui, Command::Run, self.offers().run.1, false);
                row(ui, Command::Do(Ask::OpenFolder), "Open folder", false);
                row(ui, Command::Do(Ask::Remove), "Remove from list", false);
                menu_line(ui);
                row(ui, Command::SelectAll, "Select all", false);
                row(ui, Command::Filter, "Filter", false);
            });
            menu(ui, "View", |ui| {
                row(ui, Command::Back, "Back", false);
                row(ui, Command::Downloads, "Downloads", self.page == Page::List);
                row(ui, Command::Add, "Add torrent", self.page == Page::Add);
                menu_line(ui);
                for (theme, name) in [
                    (ThemePreference::System, "Follow system theme"),
                    (ThemePreference::Light, "Light"),
                    (ThemePreference::Dark, "Dark"),
                ] {
                    row(ui, Command::Theme(theme), name, self.theme == theme);
                }
                menu_line(ui);
                row(ui, Command::Larger, "Larger", false);
                row(ui, Command::Smaller, "Smaller", false);
                let normal = ui.ctx().zoom_factor() == 1.;
                row(ui, Command::Normal, "100 %", normal);
            });
            menu(ui, "Settings", |ui| {
                let page = settings::Page::Network;
                row(ui, Command::Settings(page), "Settings…", false);
                let page = settings::Page::DefaultApp;
                row(ui, Command::Settings(page), "Default torrent app…", false);
            });
            menu(ui, "Help", |ui| {
                row(ui, Command::Help, "How to use Bear Torrent", false);
                row(ui, Command::About, "About Bear Torrent", false);
            });
        });
        if let Some(command) = chosen {
            self.run(command, ui.ctx());
        }
    }

    fn views_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 0.;
            let back = Command::Back;
            let can = self.can(back).is_ok();
            let keys = ui.ctx().format_shortcut(&back.keys().unwrap());
            if icon_button(ui, can, Icon::Back, &format!("Back ({keys})")).clicked() {
                self.run(back, ui.ctx());
            }
            let list = match self.items.len() {
                0 => "Downloads".into(),
                n => format!("Downloads ({n})"),
            };
            let here = matches!(self.page, Page::List | Page::Item(_));
            if view(ui, Icon::Downloads, &list, here).clicked() {
                self.page = Page::List;
            }
            if view(ui, Icon::Add, "Add torrent", !here).clicked() && here {
                self.run(Command::Add, ui.ctx());
            }
        });
    }

    /// A command in the bar of a page. Its tooltip says why it cannot be used.
    fn command(&mut self, ui: &mut egui::Ui, command: Command, name: &str) {
        let can = self.can(command);
        let button = tool(ui, can.is_ok(), name);
        let keys = command.keys().map(|k| ui.ctx().format_shortcut(&k));
        let button = match (can, keys) {
            (Err(why), _) => button.on_disabled_hover_text(why),
            (_, Some(keys)) => button.on_hover_text(format!("{name} ({keys})")),
            _ => button,
        };
        if button.clicked() {
            self.run(command, ui.ctx());
        }
    }

    fn page_bar(&mut self, ui: &mut egui::Ui) {
        if let Page::Item(id) = self.page {
            let Some(item) = self.item(id) else { return };
            let p = item.progress();
            if matches!(p.phase, Phase::Finding | Phase::Review) {
                self.review_buttons(ui, id);
                return;
            }
        }
        let run = self.offers().run.1;
        self.command(ui, Command::Run, run);
        self.command(ui, Command::Do(Ask::OpenFolder), "Open folder");
        self.command(ui, Command::Do(Ask::Remove), "Remove from list");
        if self.page == Page::List {
            let right = egui::Layout::right_to_left(egui::Align::Center);
            ui.with_layout(right, |ui| {
                let keys = Command::Filter.keys().unwrap();
                let hint = format!("Filter  ({})", ui.ctx().format_shortcut(&keys));
                let edit = egui::TextEdit::singleline(&mut self.table.filter)
                    .hint_text(hint)
                    .desired_width(ui.available_width().min(170.) - 12.);
                let edit = field(ui, edit, filter_id());
                if std::mem::take(&mut self.focus_filter) {
                    edit.request_focus();
                }
            });
        }
    }

    fn review_buttons(&mut self, ui: &mut egui::Ui, id: u64) {
        let Some(item) = self.item(id) else { return };
        let p = item.progress();
        if let (Phase::Review, Some(plan)) = (p.phase, &p.review) {
            let choice = plan.choice(&item.skipped);
            let existing = choice.existing > 0;
            let why = review_block(&choice, plan.most, item.overwrite);
            let text = if existing {
                "Resume download"
            } else {
                "Start download"
            };
            let button = main_button(ui, why.is_none(), text);
            if button.on_disabled_hover_text(why.unwrap_or("")).clicked() {
                if let Some(task) = &item.task {
                    let _ = task.commands.send(Action::Begin(item.skipped.clone()));
                }
                self.page = Page::List;
                self.next_link();
                return;
            }
        }
        // Back to the form, for example to choose another folder.
        let cancel = tool(ui, true, "Cancel");
        if cancel
            .on_hover_text("Back to the link and the folder")
            .clicked()
        {
            let input = item.job.input.clone();
            self.remove(id);
            self.source = input;
            self.page = Page::Add;
        }
    }

    pub fn window(&mut self, ui: &mut egui::Ui) {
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
        let before = self.page;
        self.shortcuts(ui);
        if let Page::Item(id) = self.page {
            if self.item(id).is_none() {
                self.page = Page::List;
            }
        }
        egui::Panel::top("menus")
            .exact_size(MENU_BAR)
            .frame(bar(c.chrome).inner_margin(egui::Margin::symmetric(4, 0)))
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| self.menu_bar(ui));
            });
        egui::Panel::top("views")
            .exact_size(VIEWS_BAR)
            .frame(bar(c.panel))
            .show(ui, |ui| self.views_bar(ui));
        self.status_bar(ui);
        if self.page != Page::Add {
            egui::Panel::top("page bar")
                .exact_size(PAGE_BAR)
                .frame(bar(c.chrome))
                .show(ui, |ui| {
                    ui.horizontal_centered(|ui| self.page_bar(ui));
                });
        }
        let page = self.page;
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(c.window).inner_margin(8))
            .show(ui, |ui| {
                if let Some(warning) = self.list_warning() {
                    note(ui, Tone::Warning, &warning, None);
                }
                if !self.notice.is_empty() {
                    note(ui, Tone::Warning, &self.notice, None);
                }
                self.no_network(ui);
                // The table scrolls by itself, below its titles.
                if page == Page::List {
                    self.list_page(ui);
                    return;
                }
                egui::ScrollArea::vertical()
                    .id_salt(format!("{page:?}"))
                    .auto_shrink(false)
                    .show(ui, |ui| match page {
                        Page::Item(id) => self.item_page(ui, id),
                        _ => self.form(ui),
                    });
            });
        if self.page != before {
            self.notice.clear();
        }
        let running = |i: &Item| !i.progress().phase.ended();
        if self.items.iter().any(running) {
            ui.ctx().request_repaint_after(Duration::from_millis(300));
        }
        // The VPN can come and go while nothing else changes.
        ui.ctx().request_repaint_after(Duration::from_secs(2));
        self.dialogs(ui.ctx());
        self.close_question(ui.ctx());
    }

    /// Say why nothing downloads while the chosen network is off.
    fn no_network(&mut self, ui: &mut egui::Ui) {
        let text = match &*self.engine.network().borrow() {
            Network::Missing(None) => "No VPN is connected, so nothing can download. \
                 Bear Torrent only downloads through a VPN, to keep your IP address \
                 private. Connect your VPN, and downloads start by themselves."
                .into(),
            Network::Missing(Some(name)) => format!(
                "“{}” is not connected, so nothing can download. You chose to use only \
                 this connection. Downloads start by themselves when it is back.",
                safety::clean(name)
            ),
            _ => return,
        };
        if note(ui, Tone::Warning, &text, Some("Network settings…")) {
            self.run(Command::Settings(settings::Page::Network), ui.ctx());
        }
    }

    fn status_bar(&mut self, ui: &mut egui::Ui) {
        let c = colors(ui);
        let shown = match self.page {
            Page::Item(id) => self.item(id).and_then(|i| i.progress().rates),
            _ => None,
        };
        let (text, fact, color) = match &*self.engine.network().borrow() {
            Network::Any => (
                "Other people can see your IP address. Pieces may upload while downloading.".into(),
                "Any network",
                None,
            ),
            Network::Only(a) => (
                format!("Connecting only through “{}”.", safety::clean(&a.name)),
                if a.vpn { "✓ VPN on" } else { "One network" },
                a.vpn.then_some(c.pass),
            ),
            Network::Missing(None) => (
                "Waiting for a VPN. Nothing connects.".into(),
                "⚠ VPN off",
                None,
            ),
            Network::Missing(Some(name)) => (
                format!("Waiting for “{}”. Nothing connects.", safety::clean(name)),
                "⚠ Not connected",
                None,
            ),
        };
        let off = matches!(&*self.engine.network().borrow(), Network::Missing(_));
        let text = shown.map_or(text, |r| r.to_string());
        let first = |phase| {
            let mut found = self.items.iter().filter(|i| i.progress().phase == phase);
            let first = found.next()?.id;
            Some((first, 1 + found.count()))
        };
        let (failed, review) = (first(Phase::Failed), first(Phase::Review));
        let mut chosen = None;
        egui::Panel::bottom("status")
            .exact_size(STATUS_BAR)
            .frame(bar(c.chrome))
            .show(ui, |ui| {
                let right = egui::Layout::right_to_left(egui::Align::Center);
                ui.with_layout(right, |ui| {
                    let settings = Command::Settings(settings::Page::Network);
                    let network = if off {
                        alarm(ui, fact, c.warn)
                    } else {
                        let text = RichText::new(fact).color(color.unwrap_or(c.text));
                        crate::controls::fact(ui, text)
                    };
                    if network
                        .on_hover_text("What downloads may connect through")
                        .clicked()
                    {
                        chosen = Some(settings);
                    }
                    for (found, text, fill) in [
                        (failed, "✕ failed", c.fail),
                        (review, "⚠ to review", c.warn),
                    ] {
                        let Some((id, n)) = found else { continue };
                        // Its own page says it already.
                        if self.page == Page::Item(id) {
                            continue;
                        }
                        let (sign, word) = text.split_once(' ').unwrap();
                        let text = format!("{sign} {n} {word}");
                        if alarm(ui, &text, fill).on_hover_text("Show it").clicked() {
                            self.table.select(id);
                            self.page = Page::Item(id);
                        }
                    }
                    let zoom = ui.ctx().zoom_factor();
                    if zoom != 1. {
                        let text = format!("{:.0} %", zoom * 100.);
                        let zoom = crate::controls::fact(ui, text.into());
                        if zoom.on_hover_text("Back to 100 %").clicked() {
                            chosen = Some(Command::Normal);
                        }
                    }
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.add(egui::Label::new(text).truncate());
                    });
                });
            });
        if let Some(command) = chosen {
            self.run(command, ui.ctx());
        }
    }

    fn list_page(&mut self, ui: &mut egui::Ui) {
        // The keyboard starts in the table.
        if ui.memory(|m| m.focused()).is_none() && matches!(self.dialog, Dialog::None) {
            ui.memory_mut(|m| m.request_focus(table_id()));
        }
        if let Some(ask) = self.table.show(ui, &self.items, table_id()) {
            self.act_on_chosen(ask, ui.ctx());
        }
    }

    fn item_page(&mut self, ui: &mut egui::Ui, id: u64) {
        let Some(item) = self.item(id) else { return };
        let p = item.progress();
        let name = RichText::new(downloads::title(&p)).monospace();
        let name = egui::Label::new(name.color(colors(ui).name)).truncate();
        ui.add(name).on_hover_text(downloads::title(&p));
        match p.review.as_ref().filter(|_| p.phase == Phase::Review) {
            None => downloads::details(ui, item, &p),
            Some(plan) => review_panel(
                ui,
                plan,
                &item.job.folder,
                &mut item.overwrite,
                &mut item.skipped,
            ),
        }
    }

    /// The page for a new torrent.
    fn form(&mut self, ui: &mut egui::Ui) {
        let id = egui::Id::unique("source");
        let mut submit = false;
        // The labels in one column, and the buttons at the end of their rows.
        let row =
            |ui: &mut egui::Ui, label: &str, text: &str, add: &mut dyn FnMut(&mut egui::Ui)| {
                let size = egui::vec2(ui.available_width(), FIELD);
                let left = egui::Layout::left_to_right(egui::Align::Center);
                ui.allocate_ui_with_layout(size, left, |ui| {
                    let words = egui::vec2(60., FIELD);
                    ui.allocate_ui_with_layout(words, left, |ui| {
                        ui.set_width(60.);
                        ui.label(label);
                    });
                    let right = egui::Layout::right_to_left(egui::Align::Center);
                    ui.with_layout(right, |ui| {
                        let button = egui::Button::new(text).min_size(egui::vec2(76., FIELD));
                        let clicked = ui.add(button).clicked();
                        ui.with_layout(left, add);
                        clicked
                    })
                    .inner
                })
                .inner
            };
        let browse = row(ui, "Torrent", "Browse…", &mut |ui| {
            let edit = egui::TextEdit::singleline(&mut self.source)
                .font(egui::TextStyle::Monospace)
                .hint_text("magnet:?xt=…")
                .desired_width(f32::INFINITY);
            let edit = field(ui, edit, id);
            if std::mem::take(&mut self.focus_source) {
                edit.request_focus();
            }
            submit = edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        });
        if browse {
            self.browse();
        }
        ui.horizontal(|ui| {
            ui.add_space(60. + GAP);
            let hint = "Paste a magnet link, choose a .torrent file, or drop files on this window.";
            ui.add(egui::Label::new(egui::RichText::new(hint).weak()).wrap());
        });
        if row(ui, "Save to", "Change…", &mut |ui| {
            path_label(ui, &self.folder)
        }) {
            if let Some(path) = rfd::FileDialog::new().pick_folder() {
                self.folder = path;
            }
        }
        ui.horizontal(|ui| {
            ui.add_space(60. + GAP);
            let text = "Keep seeding after completion";
            if tick(ui, Some(self.seed), text, text).clicked() {
                self.seed = !self.seed;
            }
        });
        ui.add_space(GAP);
        ui.horizontal(|ui| {
            ui.add_space(60. + GAP);
            let ready = !self.source.trim().is_empty();
            let button = main_button(ui, ready, "Review torrent");
            let why = "Enter a magnet link or choose a file first.";
            submit |= button.on_disabled_hover_text(why).clicked();
            submit &= ready;
            if !self.waiting.is_empty() {
                if ui.button("Skip").clicked() {
                    self.next_link();
                }
                ui.weak(format!("{} more waiting", self.waiting.len()));
            }
        });
        if submit {
            self.add(ui.ctx());
        }
    }
}

fn table_id() -> egui::Id {
    egui::Id::unique("table of downloads")
}

fn filter_id() -> egui::Id {
    egui::Id::unique("filter downloads")
}

/// Both return true when they close.
fn help(ctx: &egui::Context) -> bool {
    let mut close = false;
    let open = dialog(ctx, "help", 460., |ui| {
        heading(ui, "How to use Bear Torrent");
        for (i, step) in [
            "Connect your VPN. Without one nothing downloads, unless you allow it in Settings.",
            "Click a magnet link in your browser, or add a link or a .torrent file here.",
            "Look at the files, untick what you do not want, and choose Start download.",
            "When it is done, choose Open folder.",
        ]
        .into_iter()
        .enumerate()
        {
            ui.label(format!("{}.  {step}", i + 1));
        }
        ui.add_space(6.);
        ui.weak(
            "If a download finds no peers for a long time, nobody may be sharing it now. \
             Every command is in the menus, with its keys.",
        );
        ui.add_space(6.);
        close = dialog_buttons(ui, &[("Close", true)]).is_some() || enter(ui, None);
    });
    close || !open
}

fn about(ctx: &egui::Context) -> bool {
    let mut close = false;
    let open = dialog(ctx, "about", 380., |ui| {
        let version = concat!("Bear Torrent ", env!("CARGO_PKG_VERSION"));
        ui.label(bold(version, BODY));
        ui.label("Downloads torrents, through your VPN.");
        ui.weak("Free software under the GNU GPL, version 3, without any warranty.");
        ui.add_space(6.);
        close = dialog_buttons(ui, &[("Close", true)]).is_some() || enter(ui, None);
    });
    close || !open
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
        self.zoom = ui.ctx().zoom_factor();
    }

    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.update(true);
        if self
            .store
            .as_ref()
            .is_some_and(|store| store.warning().is_some())
        {
            rfd::MessageDialog::new()
                .set_title("Bear Torrent")
                .set_description("The last changes to the download list could not be saved. Check which transfers resume the next time you open Bear Torrent.")
                .show();
        }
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
        storage.set_string("zoom", self.zoom.to_string());
        let theme = match self.theme {
            ThemePreference::System => "system",
            ThemePreference::Light => "light",
            ThemePreference::Dark => "dark",
        };
        storage.set_string("theme", theme.into());
    }

    fn persist_egui_memory(&self) -> bool {
        false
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
        install(&ctx);
        let mut output = ctx.run_ui(Default::default(), |ui| client.window(ui));
        output.textures_delta.clear();
        assert!(!output.shapes.is_empty());
    }

    #[tokio::test]
    async fn missing_store_warning_survives_navigation() {
        let mut c = client(None, &[]);
        assert!(c.list_warning().is_some());
        c.page = Page::List;
        draw(&mut c);
        assert!(c.list_warning().is_some());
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
        for page in [Page::List, Page::Add].into_iter().chain(items) {
            client.page = page;
            draw(&mut client);
            assert_eq!(client.page, page);
        }
        use settings::Page::{DefaultApp, Look, Network, Speed};
        let pages = [Network, Speed, DefaultApp, Look].map(Command::Settings);
        for command in pages.into_iter().chain([Command::Help, Command::About]) {
            client.run(command, &egui::Context::default());
            draw(&mut client);
            assert!(!matches!(client.dialog, Dialog::None));
        }
        client.dialog = Dialog::None;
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
        assert_eq!(client.store.as_ref().unwrap().load().len(), 1);
        client.act(1, Ask::Remove, &egui::Context::default());
        assert!(client.items.is_empty() && client.store.as_ref().unwrap().load().is_empty());
        assert_eq!(client.page, Page::List);
    }
}

#[cfg(test)]
mod review_regression {
    use super::*;
    use crate::transfer::{Progress, Transfer};

    fn client(dir: &std::path::Path) -> Client {
        let engine = Engine::new(Limits::default(), Choice::Any, true);
        let store = Store::new(dir.into()).unwrap();
        let mut c = Client::new(engine, Some(store), vec![], mpsc::channel().1);
        c.page = Page::List;
        c
    }
    fn change(item: &mut Item, change: impl FnOnce(&mut Progress)) {
        let task = item.task.as_mut().unwrap();
        let mut data = task.progress.borrow().clone();
        change(&mut data);
        task.progress = tokio::sync::watch::channel(data).1;
    }
    #[tokio::test]
    async fn late_magnet_preserves_the_running_download() {
        let d = tempfile::tempdir().unwrap();
        let mut c = client(d.path());
        let mut early = Item::fake(1, Phase::Finding, false);
        change(&mut early, |p| p.torrent = None);
        let mut other = Item::fake(1, Phase::Active, false);
        other.id = 2;
        other.job.folder = d.path().join("chosen");
        other.skipped.insert(7);
        let (sender, receiver) = tokio::sync::mpsc::unbounded_channel();
        other.task.as_mut().unwrap().commands = sender;
        c.items = vec![early, other];
        c.update(false);
        assert!(!receiver.is_closed());
        c.page = Page::Item(1);
        c.items[0].task = Some(Transfer::fake(Phase::Review, false, 1));
        c.update(false);
        let disk = c.store.as_ref().unwrap().load();
        assert_eq!(c.items.len(), 1);
        assert_eq!(c.items[0].id, 2, "the accepted download should win");
        assert_eq!(c.items[0].progress().phase, Phase::Active);
        assert!(!receiver.is_closed());
        assert_eq!(disk.len(), 1);
        assert_eq!(disk[0].id, 2);
        assert_eq!(c.page, Page::Item(2));
        assert_eq!(disk[0].job.folder, d.path().join("chosen"));
        assert!(disk[0].skipped.contains(&7));
        assert!(disk[0].should_go_on());
    }
    #[tokio::test]
    async fn filtering_limits_bulk_removal_to_visible_rows() {
        let d = tempfile::tempdir().unwrap();
        let mut c = client(d.path());
        c.items = vec![
            Item::fake(1, Phase::Active, false),
            Item::fake(2, Phase::Active, false),
        ];
        change(&mut c.items[1], |p| p.title = "Other".into());
        c.update(false);
        let ctx = egui::Context::default();
        install(&ctx);
        c.run(Command::SelectAll, &ctx);
        // A shortcut can arrive before the next table draw.
        c.table.filter = "Nothing matches".into();
        assert!(c.offers().any.is_err());
        c.run(Command::Do(Ask::Remove), &ctx);
        assert_eq!(c.items.len(), 2);
        c.table.filter = "Other".into();
        let mut output = ctx.run_ui(Default::default(), |ui| c.window(ui));
        output.textures_delta.clear();
        assert_eq!(c.chosen().map(|i| i.id).collect::<Vec<_>>(), [2]);
        c.run(Command::Do(Ask::Remove), &ctx);
        assert_eq!(c.items.len(), 1);
        assert_eq!(c.items[0].id, 1);
        let disk = c.store.as_ref().unwrap().load();
        assert_eq!(disk.len(), 1);
        assert_eq!(disk[0].id, 1);
        assert!(disk[0].should_go_on());
    }
    #[tokio::test]
    async fn bulk_pause_skips_checking_files_in_either_order() {
        let d = tempfile::tempdir().unwrap();
        let mut c = client(d.path());
        let ctx = egui::Context::default();
        for checking_first in [false, true] {
            let mut checking = Item::fake(1, Phase::Active, false);
            let mut live = Item::fake(2, Phase::Active, false);
            change(&mut checking, |p| p.ready = false);
            change(&mut live, |p| p.ready = true);
            let (tx, checking_commands) = tokio::sync::mpsc::unbounded_channel();
            checking.task.as_mut().unwrap().commands = tx;
            let (tx, mut live_commands) = tokio::sync::mpsc::unbounded_channel();
            live.task.as_mut().unwrap().commands = tx;
            c.items = vec![live, checking];
            if checking_first {
                c.items.reverse();
            }
            c.table.select(1);
            assert!(c.can(Command::Run).is_err());
            c.run(Command::SelectAll, &ctx);
            assert!(c.can(Command::Run).is_ok());
            c.run(Command::Run, &ctx);
            assert!(matches!(live_commands.try_recv(), Ok(Action::Pause)));
            assert!(checking_commands.is_empty());
        }
    }

    #[test]
    fn conflicts_block_start_even_after_confirming_overwrite() {
        let mut choice = crate::transfer::Choice {
            files: 2,
            existing: 1,
            conflicts: 1,
            ..Default::default()
        };
        assert!(review_block(&choice, None, true).is_some());
        choice.conflicts = 0;
        assert!(review_block(&choice, None, false).is_some());
        assert!(review_block(&choice, None, true).is_none());
    }

    #[test]
    fn duplicate_lookup_is_linear_for_distinct_rows() {
        use std::cell::Cell;
        use std::hash::{Hash, Hasher};
        #[derive(Clone, Copy)]
        struct Key<'a>(u64, &'a Cell<usize>);
        impl PartialEq for Key<'_> {
            fn eq(&self, other: &Self) -> bool {
                self.1.set(self.1.get() + 1);
                self.0 == other.0
            }
        }
        impl Eq for Key<'_> {}
        impl Hash for Key<'_> {
            fn hash<H: Hasher>(&self, h: &mut H) {
                self.0.hash(h);
            }
        }
        // Count comparisons, independent of timer precision and machine load.
        // Allow collisions, but never a full search for each of 5,000 rows.
        let comparisons = Cell::new(0);
        let rows = (0..5_000).map(|id| (Key(id, &comparisons), id, true));
        assert!(duplicates(rows).is_empty());
        assert!(comparisons.get() < 5_000 * 10);
        let rows = [
            ("a", 1, false),
            ("a", 2, false),
            ("a", 3, true),
            ("b", 4, true),
            ("b", 5, false),
        ];
        let replaced = duplicates(rows.into_iter());
        assert_eq!(replaced, HashMap::from([(1, 3), (2, 3), (5, 4)]));
    }

    #[tokio::test]
    async fn retry_failed_pause_save_on_exit() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path().join("transfers");
        let backup = d.path().join("backup");
        let mut c = client(&dir);
        c.items = vec![Item::fake(1, Phase::Active, false)];
        c.update(false);
        assert!(c.store.as_ref().unwrap().load()[0].should_go_on());
        std::fs::rename(&dir, &backup).unwrap();
        change(&mut c.items[0], |p| p.phase = Phase::Paused);
        c.update(false);
        assert!(c.store.as_ref().unwrap().flush().is_err());
        assert!(c.list_warning().is_some());
        std::fs::rename(&backup, &dir).unwrap();
        c.update(true);
        assert!(c.list_warning().is_none());
        let disk = c.store.as_ref().unwrap().load();
        assert_eq!(disk.len(), 1);
        assert!(
            !disk[0].should_go_on(),
            "a pause must survive a recovered storage outage"
        );
    }
    #[tokio::test]
    async fn failed_removal_is_visible_or_retried() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path().join("transfers");
        let backup = d.path().join("backup");
        let mut c = client(&dir);
        c.items = vec![Item::fake(1, Phase::Active, false)];
        c.update(false);
        c.store.as_ref().unwrap().flush().unwrap();
        std::fs::rename(&dir, &backup).unwrap();
        c.remove(1);
        assert!(c.store.as_ref().unwrap().flush().is_err());
        assert!(c.list_warning().is_some());
        std::fs::rename(&backup, &dir).unwrap();
        c.update(true);
        assert!(c.list_warning().is_none());
        assert!(c.store.as_ref().unwrap().load().is_empty());
    }
}
