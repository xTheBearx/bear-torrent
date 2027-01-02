//! Desktop application state and the eframe event loop.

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
use eframe::egui::{
    self, Key, KeyboardShortcut, Modifiers, RichText, ThemePreference,
};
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

mod commands;
mod dialogs;
mod form_commands;
mod help;
mod keys;
mod lifecycle;
mod preferences;
mod redraw;
mod release;
#[cfg(test)]
mod review_regression;
mod shutdown;
mod state;
mod status;
#[cfg(test)]
mod tests;
mod updates;
mod view;
mod wheel;

use crate::background::Pending;
use commands::{Appearance, Command, SystemAction};
use dialogs::Dialog;
use lifecycle::{Pick, Startup};

pub use preferences::Saved;
use shutdown::Shutdown;

#[cfg(test)]
use state::duplicates;

#[cfg(test)]
use view::review_block;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Page {
    List,
    Add,
    Help,
    /// One transfer: its review, then its details.
    Item(u64),
}

pub struct Client {
    engine: Engine,
    pub page: Page,
    /// The page that Back left.
    forward: Option<Page>,
    pub items: Vec<Item>,
    table: Table,
    store: Option<Store>,
    data_directory: Option<PathBuf>,
    kept: Kept,
    startup: Option<Pending<Startup>>,
    picker: Option<(Pick, Pending<Option<PathBuf>>)>,
    opening: Option<Pending<bool>>,
    shutdown: Shutdown,
    pub source: String,
    /// Links that arrived while another was being added.
    waiting: VecDeque<String>,
    /// Links from later starts and from macOS.
    incoming: mpsc::Receiver<Vec<String>>,
    folder: PathBuf,
    seed: bool,
    /// Give the keyboard to a field.
    wants: Wants,
    limits: Limits,
    /// What transfers may connect through.
    choice: Choice,
    dialog: Dialog,
    help: help::Help,
    /// Something to say once, at the top of the page.
    notice: String,
    closing: Closing,
    /// The user is looking at this window.
    focused: Arc<AtomicBool>,
    look: Look,
}

/// What is remembered about what was saved.
#[derive(Default)]
struct Kept {
    /// Said while some of the list could not be restored.
    warning: Option<String>,
    /// The chosen folder, while it is not there.
    away: Option<PathBuf>,
    /// The network choice last written to disk.
    choice: Option<Choice>,
}

/// The theme and the size of the window's contents.
struct Look {
    theme: ThemePreference,
    zoom: f32,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            theme: ThemePreference::Dark,
            zoom: 1.,
        }
    }
}

/// Pending input and keyboard focus requests.
struct Wants {
    /// Wheel notches waiting for the next visible frame.
    wheel_lines: f32,
    link: bool,
    filter: bool,
    /// What had the keyboard at the end of the last frame.
    had: Option<egui::Id>,
}

impl Wants {
    /// As at the start: the field for a link.
    fn link() -> Self {
        Self {
            wheel_lines: 0.,
            link: true,
            filter: false,
            had: None,
        }
    }
}

/// Closing the window interrupts downloads, so ask first.
#[derive(Default, Clone, Copy, PartialEq, Debug)]
enum Closing {
    #[default]
    No,
    Asking,
    Agreed,
}

impl Client {
    pub fn new(
        engine: Engine,
        store: Option<Store>,
        links: Vec<String>,
        incoming: mpsc::Receiver<Vec<String>>,
    ) -> Self {
        let mut client = Self::empty(engine, incoming);
        client.store = store;
        client.open(links);
        client
    }

    fn empty(engine: Engine, incoming: mpsc::Receiver<Vec<String>>) -> Self {
        Self {
            engine,
            page: Page::Add,
            forward: None,
            items: Vec::new(),
            data_directory: None,
            kept: Default::default(),
            startup: None,
            picker: None,
            opening: None,
            shutdown: Shutdown::Idle,
            store: None,
            source: String::new(),
            waiting: VecDeque::new(),
            incoming,
            folder: PathBuf::new(),
            seed: false,
            wants: Wants::link(),
            table: Table::default(),
            dialog: Dialog::None,
            help: Default::default(),
            limits: Limits::default(),
            choice: Choice::default(),
            notice: String::new(),
            closing: Closing::No,
            focused: Arc::new(AtomicBool::new(true)),
            look: Look::default(),
        }
    }
}

fn table_id() -> egui::Id {
    egui::Id::unique("table of downloads")
}

fn filter_id() -> egui::Id {
    egui::Id::unique("filter downloads")
}

impl Client {
    /// Settings of the system may have changed while the user was away.
    fn see_focus(&self, focused: bool) {
        if !self.focused.swap(focused, Ordering::Relaxed) && focused {
            crate::motion::look();
        }
    }
}

impl eframe::App for Client {
    fn reuse_pointer_frames(&self) -> bool {
        true
    }

    fn raw_input_hook(
        &mut self,
        _: &egui::Context,
        input: &mut egui::RawInput,
    ) {
        if self.page == Page::List && matches!(self.dialog, Dialog::None) {
            self.wants.wheel_lines += wheel::take_lines(input);
        }
    }

    /// Runs even while the window is minimized.
    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        let (close, focused) = ctx.input(|i| {
            let window = i.viewport();
            (window.close_requested(), window.focused != Some(false))
        });
        self.see_focus(focused);
        let show = || {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        };
        self.poll_desktop(ctx);
        while self.picker.is_none() && self.shutdown.idle() {
            let Ok(links) = self.incoming.try_recv() else {
                break;
            };
            self.open(links);
            show();
        }
        if close && !self.request_close(ctx) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            show();
            ctx.request_repaint();
            return;
        }
        if self.shutdown.idle() {
            self.update(false);
        } else {
            self.poll_shutdown(ctx);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        wheel::apply(ui.ctx(), &mut self.wants.wheel_lines);
        self.window(ui);
        self.keep_choice(frame);
        self.look.zoom = ui.ctx().zoom_factor();
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        self.save_settings(storage);
    }

    fn persist_egui_memory(&self) -> bool {
        false
    }
}
