//! Desktop navigation and application menu commands.

use super::*;

type MenuRow<'a> = dyn FnMut(&mut egui::Ui, Command, &str, bool) + 'a;

fn style_menu(ui: &mut egui::Ui) {
    let p = colors(ui);
    ui.spacing_mut().item_spacing.x = 0.;
    ui.spacing_mut().button_padding = egui::vec2(8., 3.);
    let w = &mut ui.visuals_mut().widgets;
    for state in [&mut w.hovered, &mut w.active, &mut w.open] {
        state.weak_bg_fill = p.selection;
        state.fg_stroke.color = p.on_selection;
        state.corner_radius = egui::CornerRadius::ZERO;
    }
}

fn system_menus(ui: &mut egui::Ui, row: &mut MenuRow<'_>) {
    menu(ui, "Settings", |ui| {
        for (page, name) in [
            (settings::Page::Network, "Settings…"),
            (settings::Page::DefaultApp, "Default torrent app…"),
        ] {
            row(
                ui,
                Command::System(SystemAction::Settings(page)),
                name,
                false,
            );
        }
    });
    menu(ui, "Help", |ui| {
        for (action, name) in [
            (SystemAction::Help, "How to use Bear Torrent"),
            (SystemAction::Diagnostics, "Open diagnostics folder"),
            (SystemAction::Updates, "Check for updates…"),
            (SystemAction::About, "About Bear Torrent"),
        ] {
            row(ui, Command::System(action), name, false);
        }
    });
}

impl Client {
    fn file_menus(&self, ui: &mut egui::Ui, row: &mut MenuRow<'_>) {
        menu(ui, "File", |ui| {
            row(
                ui,
                Command::System(SystemAction::OpenFile),
                "Open torrent file…",
                false,
            );
            row(ui, Command::AddLink, "Add magnet link…", false);
            row(ui, Command::ChooseFolder, "Choose download folder…", false);
            menu_line(ui);
            row(ui, Command::System(SystemAction::Quit), "Quit", false);
        });
        menu(ui, "Download", |ui| {
            row(ui, Command::Review, "Review torrent", false);
            row(ui, Command::Begin, self.begin_name(), false);
            row(ui, Command::CancelReview, "Cancel", false);
            row(ui, Command::Skip, "Skip", false);
            menu_line(ui);
            row(ui, Command::Do(Ask::Show), "Show details", false);
            row(ui, Command::Run, self.offers().run.1, false);
            row(ui, Command::Do(Ask::OpenFolder), "Open folder", false);
            row(ui, Command::Do(Ask::Remove), "Remove from list", false);
            menu_line(ui);
            row(ui, Command::SelectAll, "Select all", false);
            row(ui, Command::Filter, "Filter", false);
        });
    }

    fn page_rows(&self, ui: &mut egui::Ui, row: &mut MenuRow<'_>) {
        row(ui, Command::Back, "Back", false);
        row(ui, Command::Forward, "Forward", false);
        row(ui, Command::Downloads, "Downloads", self.page == Page::List);
        row(ui, Command::Add, "Add torrent", self.page == Page::Add);
        row(ui, Command::Help, "Help", self.page == Page::Help);
    }

    fn view_menu(&self, ui: &mut egui::Ui, row: &mut MenuRow<'_>) {
        menu(ui, "View", |ui| {
            self.page_rows(ui, row);
            menu_line(ui);
            self.sort_rows(ui, row);
            menu_line(ui);
            for (theme, name) in [
                (ThemePreference::System, "Follow system theme"),
                (ThemePreference::Light, "Light"),
                (ThemePreference::Dark, "Dark"),
            ] {
                row(
                    ui,
                    Command::Appearance(Appearance::Theme(theme)),
                    name,
                    self.look.theme == theme,
                );
            }
            menu_line(ui);
            row(ui, Command::Appearance(Appearance::Larger), "Larger", false);
            row(
                ui,
                Command::Appearance(Appearance::Smaller),
                "Smaller",
                false,
            );
            let normal = ui.ctx().zoom_factor() == 1.;
            row(ui, Command::Appearance(Appearance::Normal), "100 %", normal);
        });
    }

    pub(super) fn menu_bar(&mut self, ui: &mut egui::Ui) {
        let mut chosen = None;
        let mut row =
            |ui: &mut egui::Ui, command: Command, name: &str, on: bool| {
                let keys = command.keys();
                let keys = keys.map(|k| key_text(ui.ctx(), &k));
                let words = [name, &keys.unwrap_or_default()];
                if menu_command(ui, self.can(command), on, words) {
                    chosen = Some(command);
                }
            };
        egui::MenuBar::new().ui(ui, |ui| {
            style_menu(ui);
            self.file_menus(ui, &mut row);
            self.view_menu(ui, &mut row);
            system_menus(ui, &mut row);
        });
        if let Some(command) = chosen {
            self.run(command, ui.ctx());
        }
    }

    fn arrow(
        &mut self,
        ui: &mut egui::Ui,
        command: Command,
        icon: Icon,
        name: &str,
    ) {
        let can = self.can(command);
        let keys = command.keys().map(|k| key_text(ui.ctx(), &k));
        let mut tip = format!("{name} ({})", keys.unwrap_or_default());
        if let Err(why) = can {
            tip = format!("{tip}. {why}");
        }
        if icon_button(ui, can.is_ok(), icon, &tip).clicked() {
            self.run(command, ui.ctx());
        }
    }

    pub(super) fn views_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 0.;
            self.arrow(ui, Command::Back, Icon::Back, "Back");
            self.arrow(ui, Command::Forward, Icon::Forward, "Forward");
            let list = match self.items.len() {
                0 => "Downloads".into(),
                n => format!("Downloads ({n})"),
            };
            let here = matches!(self.page, Page::List | Page::Item(_));
            if view(ui, Icon::Downloads, &list, here).clicked() {
                self.page = Page::List;
            }
            let adding = self.page == Page::Add;
            if view(ui, Icon::Add, "Add torrent", adding).clicked() && !adding {
                self.run(Command::Add, ui.ctx());
            }
            let helping = self.page == Page::Help;
            if view(ui, Icon::Help, "Help", helping).clicked() {
                self.run(Command::Help, ui.ctx());
            }
        });
    }
}
