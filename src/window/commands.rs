//! Command dispatch, selection and keyboard handling.

use super::{help, updates::Updates, *};

/// Everything in the menus.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Command {
    System(SystemAction),
    Appearance(Appearance),
    AddLink,
    Do(Ask),
    /// Pause or resume.
    Run,
    SelectAll,
    Filter,
    Downloads,
    Add,
    Back,
    Forward,
    /// The help view, where it was left.
    Help,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Appearance {
    Theme(ThemePreference),
    Larger,
    Smaller,
    Normal,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum SystemAction {
    OpenFile,
    Quit,
    Settings(settings::Page),
    Help,
    About,
    Diagnostics,
    Updates,
}

impl SystemAction {
    fn keys(self) -> Option<KeyboardShortcut> {
        let ctrl = |key| Some(KeyboardShortcut::new(Modifiers::COMMAND, key));
        let only = |key| Some(KeyboardShortcut::new(Modifiers::NONE, key));
        match self {
            Self::OpenFile => ctrl(Key::O),
            Self::Quit => ctrl(Key::Q),
            Self::Settings(settings::Page::Network) => ctrl(Key::Comma),
            Self::Help => only(Key::F1),
            _ => None,
        }
    }
}

impl Appearance {
    fn keys(self) -> Option<KeyboardShortcut> {
        use egui::gui_zoom::kb_shortcuts as zoom;
        match self {
            // The window toolkit acts on these three itself.
            Self::Larger => Some(zoom::ZOOM_IN),
            Self::Smaller => Some(zoom::ZOOM_OUT),
            Self::Normal => Some(zoom::ZOOM_RESET),
            _ => None,
        }
    }
}

impl Command {
    fn local_keys(self) -> Option<KeyboardShortcut> {
        let only = |key| Some(KeyboardShortcut::new(Modifiers::NONE, key));
        match self {
            Self::Do(Ask::Show) => only(Key::Enter),
            Self::Do(Ask::Remove) => only(Key::Delete),
            Self::Run => only(Key::Space),
            _ => None,
        }
    }

    /// Ctrl and the number of the view.
    fn view_keys(self) -> Option<KeyboardShortcut> {
        let number = match self {
            Self::Downloads => Key::Num1,
            Self::Add => Key::Num2,
            _ => Key::Num3,
        };
        Some(KeyboardShortcut::new(Modifiers::COMMAND, number))
    }

    pub(super) fn keys(self) -> Option<KeyboardShortcut> {
        let ctrl = |key| Some(KeyboardShortcut::new(Modifiers::COMMAND, key));
        match self {
            Self::AddLink => ctrl(Key::L),
            Self::SelectAll => ctrl(Key::A),
            Self::Filter => ctrl(Key::F),
            Self::Downloads | Self::Add | Self::Help => self.view_keys(),
            Self::Back => {
                Some(KeyboardShortcut::new(Modifiers::ALT, Key::ArrowLeft))
            }
            Self::Forward => {
                Some(KeyboardShortcut::new(Modifiers::ALT, Key::ArrowRight))
            }
            Self::Appearance(action) => action.keys(),
            Self::System(action) => action.keys(),
            _ => self.local_keys(),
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
            Page::Add | Page::Help => false,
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

    /// The page that Back left, while it is still there.
    fn ahead(&self) -> Option<Page> {
        let there = |page: &Page| match page {
            Page::Item(id) => self.items.iter().any(|item| item.id == *id),
            _ => true,
        };
        self.forward
            .filter(|_| self.page == Page::List)
            .filter(there)
    }

    /// Why a command cannot be used now.
    pub(super) fn can(&self, command: Command) -> Result<(), &'static str> {
        let list = self.page == Page::List;
        match command {
            Command::Do(Ask::Show) if !list => Err("Its details are shown."),
            Command::Do(_) => self.offers().any,
            Command::Run => self.offers().run.2,
            Command::System(
                SystemAction::Diagnostics | SystemAction::Updates,
            ) if self.data_directory.is_none() => {
                Err("No data folder is available.")
            }
            Command::Filter if self.page == Page::Help => Ok(()),
            Command::SelectAll | Command::Filter if !list => {
                Err("Show the downloads first.")
            }
            Command::Back if list => Err("This is the first page."),
            Command::Forward if self.ahead().is_none() => {
                Err("There is no page ahead.")
            }
            _ => Ok(()),
        }
    }

    pub(super) fn run(&mut self, command: Command, ctx: &egui::Context) {
        if self.can(command).is_err() {
            return;
        }
        match command {
            Command::AddLink | Command::Add => {
                self.page = Page::Add;
                self.wants.link = true;
            }
            Command::Do(ask) => self.act_on_chosen(ask, ctx),
            Command::Run => self.act_on_chosen(self.offers().run.0, ctx),
            Command::SelectAll => self.table.select_all(&self.items),
            Command::Filter => self.wants.filter = true,
            Command::Downloads
            | Command::Back
            | Command::Forward
            | Command::Help => self.go(command),
            Command::Appearance(action) => self.adjust_view(action, ctx),
            Command::System(action) => self.system_action(action, ctx),
        }
    }

    fn go(&mut self, command: Command) {
        match command {
            Command::Forward => self.page = self.ahead().unwrap_or(self.page),
            Command::Help => self.page = Page::Help,
            _ => {
                if command == Command::Back {
                    self.forward = Some(self.page);
                }
                self.page = Page::List;
            }
        }
    }

    fn adjust_view(&mut self, action: Appearance, ctx: &egui::Context) {
        match action {
            Appearance::Theme(theme) => self.set_theme(theme, ctx),
            Appearance::Larger => egui::gui_zoom::zoom_in(ctx),
            Appearance::Smaller => egui::gui_zoom::zoom_out(ctx),
            Appearance::Normal => ctx.set_zoom_factor(1.),
        }
    }

    fn settings(&mut self, page: settings::Page) {
        let values = Values {
            limits: self.limits,
            choice: self.choice.clone(),
            theme: self.look.theme,
        };
        self.dialog = Dialog::Settings(Box::new(Settings::new(values, page)));
    }

    fn system_action(&mut self, action: SystemAction, ctx: &egui::Context) {
        match action {
            SystemAction::OpenFile => {
                self.page = Page::Add;
                self.pick(ctx, Pick::Torrent);
            }
            SystemAction::Quit => {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close)
            }
            SystemAction::Settings(page) => self.settings(page),
            // F1 starts at the start.
            SystemAction::Help => {
                self.help = Default::default();
                self.page = Page::Help;
            }
            SystemAction::About => self.dialog = Dialog::About,
            SystemAction::Updates => self.look_for_updates(ctx),
            SystemAction::Diagnostics => {
                if let Some(folder) = self.data_directory.clone() {
                    self.show_folder(ctx, folder);
                }
            }
        }
    }

    fn look_for_updates(&mut self, ctx: &egui::Context) {
        if let Some(data) = self.data_directory.clone() {
            let updates = Updates::new(self.engine.clone(), data, ctx);
            self.dialog = Dialog::Updates(Box::new(updates));
        }
    }

    fn set_theme(&mut self, theme: ThemePreference, ctx: &egui::Context) {
        self.look.theme = theme;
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

    fn dispatch_shortcuts(&mut self, ctx: &egui::Context, free: bool) {
        let mut commands = vec![
            Command::System(SystemAction::OpenFile),
            Command::AddLink,
            Command::System(SystemAction::Quit),
            Command::Filter,
            Command::Downloads,
            Command::Add,
            Command::Back,
            Command::Forward,
            Command::Help,
            Command::System(SystemAction::Settings(settings::Page::Network)),
            Command::System(SystemAction::Help),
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
    }

    /// One step back: empty a filter, then return to the list.
    fn escape(&mut self, focus: Option<egui::Id>, free: bool) {
        if focus == Some(filter_id()) && !self.table.filter.is_empty() {
            self.table.filter.clear();
            self.wants.filter = true;
        } else if focus == Some(help::search_id())
            && !self.help.search.is_empty()
        {
            self.help.search.clear();
            self.wants.filter = true;
        } else if free || self.page == Page::Help {
            self.page = Page::List;
        }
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
        self.dispatch_shortcuts(ctx, free);
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.escape(focus, free);
        }
        // Ctrl and the wheel.
        let zoom = ctx.input(|i| i.zoom_delta());
        let help = self.page == Page::Help;
        if zoom != 1. && !(help && self.help.zoom(ctx, zoom)) {
            ctx.set_zoom_factor((ctx.zoom_factor() * zoom).clamp(0.5, 3.));
        }
    }
}

#[cfg(test)]
impl Command {
    /// Every command that can have a key.
    pub(super) fn all() -> Vec<Self> {
        use settings::Page::Network;
        use SystemAction::{OpenFile, Quit, Settings};
        let mut all = vec![Self::AddLink, Self::SelectAll, Self::Filter];
        all.extend([Self::Downloads, Self::Add, Self::Help, Self::Back]);
        all.extend([Self::Forward, Self::Run]);
        all.extend([Self::Do(Ask::Show), Self::Do(Ask::Remove)]);
        let system = [OpenFile, Quit, Settings(Network), SystemAction::Help];
        all.extend(system.map(Self::System));
        let zoom =
            [Appearance::Larger, Appearance::Smaller, Appearance::Normal];
        all.extend(zoom.map(Self::Appearance));
        all
    }
}

#[cfg(test)]
fn press_delete(client: &mut Client, free: bool) {
    let ctx = egui::Context::default();
    let key = egui::Event::Key {
        key: Key::Delete,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    let input = egui::RawInput {
        events: vec![key],
        ..Default::default()
    };
    ctx.run_ui(input, |ui| client.dispatch_shortcuts(ui.ctx(), free))
        .drop_without_applying_deltas();
}

#[tokio::test]
async fn delete_shortcut_is_reserved_for_the_editor_while_typing() {
    let mut client = super::tests::client(None, &[]);
    client.items.push(Item::fake(1, Phase::Complete, true));
    client.page = Page::List;
    client.table.select(1);
    press_delete(&mut client, false);
    assert_eq!(client.items.len(), 1);
    press_delete(&mut client, true);
    assert!(client.items.is_empty());
}

#[test]
fn settings_and_zoom_list_the_shortcuts_they_handle() {
    use egui::gui_zoom::kb_shortcuts as zoom;
    let settings = |page| Command::System(SystemAction::Settings(page)).keys();
    assert_eq!(
        settings(settings::Page::Network),
        Some(KeyboardShortcut::new(Modifiers::COMMAND, Key::Comma))
    );
    assert_eq!(settings(settings::Page::DefaultApp), None);
    assert_eq!(
        Command::Appearance(Appearance::Normal).keys(),
        Some(zoom::ZOOM_RESET)
    );
    assert_eq!(
        Command::Do(Ask::Remove).keys(),
        Some(KeyboardShortcut::new(Modifiers::NONE, Key::Delete))
    );
}
