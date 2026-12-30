//! Page rendering, menus, status and download review.

use super::*;

pub(super) fn review_block(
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
                row(ui, Command::Diagnostics, "Open diagnostics folder", false);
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
            if matches!(p.phase(), Phase::Finding | Phase::Review) {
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
        if let (Phase::Review, Some(plan)) = (p.phase(), &p.review) {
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
        if self.show_blocking_status(ui) {
            return;
        }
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
        let running = |i: &Item| !i.progress().phase().ended();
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
            let mut found = self.items.iter().filter(|i| i.progress().phase() == phase);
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
        match p.review.as_ref().filter(|_| p.phase() == Phase::Review) {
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
            self.pick(ui.ctx(), Pick::Torrent);
        }
        ui.horizontal(|ui| {
            ui.add_space(60. + GAP);
            let hint = "Paste a magnet link, choose a .torrent file, or drop files on this window.";
            ui.add(egui::Label::new(egui::RichText::new(hint).weak()).wrap());
        });
        if row(ui, "Save to", "Change…", &mut |ui| {
            path_label(ui, &self.folder)
        }) {
            self.pick(ui.ctx(), Pick::Folder);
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
