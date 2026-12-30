//! Command dispatch, selection and keyboard handling.

use super::*;

/// Everything in the menus.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Command {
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
    Diagnostics,
}

impl Command {
    pub(super) fn keys(self) -> Option<KeyboardShortcut> {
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
            Self::Back => {
                Some(KeyboardShortcut::new(Modifiers::ALT, Key::ArrowLeft))
            }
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

impl Client {
    pub(super) fn act(&mut self, id: u64, ask: Ask, ctx: &egui::Context) {
        let Some(item) = self.item(id) else { return };
        let progress = item.progress();
        let phase = progress.phase();
        let send = |action| {
            if let Some(task) = &item.task {
                let _ = task.commands.send(action);
            }
        };
        match ask {
            Ask::Show => self.page = Page::Item(id),
            Ask::Pause if downloads::can_pause(&progress) => {
                send(Action::Pause)
            }
            Ask::Resume if phase == Phase::Paused => send(Action::Resume),
            Ask::Resume if matches!(phase, Phase::Stopped | Phase::Failed) => {
                self.start(id, ctx)
            }
            Ask::Pause | Ask::Resume => {}
            Ask::Remove => self.remove(id),
            Ask::OpenFolder => {
                let folder = item.job.folder.clone();
                self.show_folder(ctx, folder);
            }
        }
    }

    /// The downloads that commands are about.
    pub(super) fn chosen(&self) -> impl Iterator<Item = &Item> {
        let selected = self.table.selection();
        self.items.iter().filter(move |item| match self.page {
            Page::Item(id) => item.id == id,
            Page::List => selected(item),
            Page::Add => false,
        })
    }

    pub(super) fn offers(&self) -> Offers {
        Offers::new(self.chosen())
    }

    pub(super) fn act_on_chosen(&mut self, ask: Ask, ctx: &egui::Context) {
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
    pub(super) fn can(&self, command: Command) -> Result<(), &'static str> {
        let list = self.page == Page::List;
        match command {
            Command::Do(Ask::Show) if !list => Err("Its details are shown."),
            Command::Do(_) => self.offers().any,
            Command::Run => self.offers().run.2,
            Command::Diagnostics if self.data_directory.is_none() => {
                Err("No data folder is available.")
            }
            Command::SelectAll | Command::Filter if !list => {
                Err("Show the downloads first.")
            }
            Command::Back if list => Err("This is the first page."),
            _ => Ok(()),
        }
    }

    pub(super) fn run(&mut self, command: Command, ctx: &egui::Context) {
        if self.can(command).is_err() {
            return;
        }
        match command {
            Command::OpenFile => {
                self.page = Page::Add;
                self.pick(ctx, Pick::Torrent);
            }
            Command::AddLink | Command::Add => {
                self.page = Page::Add;
                self.focus_source = true;
            }
            Command::Quit => {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close)
            }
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
                self.dialog =
                    Dialog::Settings(Box::new(Settings::new(values, page)));
            }
            Command::Help => self.dialog = Dialog::Help,
            Command::About => self.dialog = Dialog::About,
            Command::Diagnostics => {
                if let Some(folder) = self.data_directory.clone() {
                    self.show_folder(ctx, folder);
                }
            }
        }
    }

    fn set_theme(&mut self, theme: ThemePreference, ctx: &egui::Context) {
        self.theme = theme;
        ctx.set_theme(theme);
    }

    pub(super) fn apply(&mut self, values: Values, ctx: &egui::Context) {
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

    /// The keys of every command, and Esc.
    pub(super) fn shortcuts(&mut self, ui: &egui::Ui) {
        let ctx = ui.ctx();
        let menu = egui::Popup::is_any_open(ctx);
        if !matches!(self.dialog, Dialog::None)
            || self.closing != Closing::No
            || menu
        {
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
}
