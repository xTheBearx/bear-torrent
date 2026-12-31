//! Page rendering, menus, status and download review.

use super::*;

mod menus;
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
                let hint =
                    format!("Filter  ({})", ui.ctx().format_shortcut(&keys));
                let edit = egui::TextEdit::singleline(&mut self.table.filter)
                    .hint_text(hint)
                    .desired_width(ui.available_width().min(170.) - 12.);
                let edit = field(ui, edit, filter_id());
                if std::mem::take(&mut self.wants.filter) {
                    edit.request_focus();
                }
            });
        }
    }

    fn begin_button(
        ui: &mut egui::Ui,
        item: &Item,
        plan: &crate::transfer::Review,
    ) -> bool {
        let choice = plan.choice(&item.skipped);
        let existing = choice.existing > 0;
        let why = review_block(&choice, plan.most, item.overwrite);
        let text = if existing {
            "Resume download"
        } else {
            "Start download"
        };
        let button = main_button(ui, why.is_none(), text);
        button.on_disabled_hover_text(why.unwrap_or("")).clicked()
    }

    fn review_buttons(&mut self, ui: &mut egui::Ui, id: u64) {
        let Some(item) = self.item(id) else { return };
        let p = item.progress();
        if let (Phase::Review, Some(plan)) = (p.phase(), &p.review) {
            if Self::begin_button(ui, item, plan) {
                if let Some(task) = &item.task {
                    let _ =
                        task.commands.send(Action::Begin(item.skipped.clone()));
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

    fn dropped_files(&mut self, ui: &egui::Ui) {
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
    }

    fn bars(&mut self, ui: &mut egui::Ui) {
        let c = colors(ui);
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
        if !matches!(self.page, Page::Add | Page::Help) {
            egui::Panel::top("page bar")
                .exact_size(PAGE_BAR)
                .frame(bar(c.chrome))
                .show(ui, |ui| {
                    ui.horizontal_centered(|ui| self.page_bar(ui));
                });
        }
    }

    fn page_content(&mut self, ui: &mut egui::Ui) {
        let c = colors(ui);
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
    }

    /// What fills the window between the bars.
    fn central(&mut self, ui: &mut egui::Ui) {
        if self.page == Page::Help {
            self.help_page(ui);
        } else {
            self.page_content(ui);
        }
    }

    fn help_page(&mut self, ui: &mut egui::Ui) {
        let focus = std::mem::take(&mut self.wants.filter);
        egui::CentralPanel::default()
            .frame(egui::Frame::new())
            .show(ui, |ui| self.help.show(ui, focus));
    }

    pub fn window(&mut self, ui: &mut egui::Ui) {
        if self.show_blocking_status(ui) {
            return;
        }
        self.dropped_files(ui);
        let before = self.page;
        self.shortcuts(ui);
        if let Page::Item(id) = self.page {
            if self.item(id).is_none() {
                self.page = Page::List;
            }
        }
        self.bars(ui);
        self.central(ui);
        if self.page != before {
            // Going somewhere new leaves nothing ahead.
            if self.page != Page::List {
                self.forward = None;
            }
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
            Network::Missing(None) => {
                "No VPN is connected, so nothing can download. Bear Torrent \
                 only downloads through a VPN, to keep your IP address \
                 private. Connect your VPN, and downloads start by \
                 themselves."
                    .into()
            }
            Network::Missing(Some(name)) => format!(
                "“{}” is not connected, so nothing can download. You chose to \
                 use only this connection. Downloads start by themselves when \
                 it is back.",
                safety::clean(name)
            ),
            _ => return,
        };
        if note(ui, Tone::Warning, &text, Some("Network settings…")) {
            self.run(
                Command::System(SystemAction::Settings(
                    settings::Page::Network,
                )),
                ui.ctx(),
            );
        }
    }

    fn list_page(&mut self, ui: &mut egui::Ui) {
        // The keyboard starts in the table.
        if ui.memory(|m| m.focused()).is_none()
            && matches!(self.dialog, Dialog::None)
        {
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
                (&mut item.overwrite, &mut item.skipped),
            ),
        }
    }
}
// The labels in one column, and the buttons at the end of their rows.
fn form_row(
    ui: &mut egui::Ui,
    label: &str,
    text: &str,
    add: impl FnOnce(&mut egui::Ui),
) -> bool {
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
            let button =
                egui::Button::new(text).min_size(egui::vec2(76., FIELD));
            let clicked = ui.add(button).clicked();
            ui.with_layout(left, add);
            clicked
        })
        .inner
    })
    .inner
}

impl Client {
    fn source_field(&mut self, ui: &mut egui::Ui) -> bool {
        let id = egui::Id::unique("source");
        let mut submit = false;
        let browse = form_row(ui, "Torrent", "Browse…", |ui| {
            let edit = egui::TextEdit::singleline(&mut self.source)
                .font(egui::TextStyle::Monospace)
                .hint_text("magnet:?xt=…")
                .desired_width(f32::INFINITY);
            let edit = field(ui, edit, id);
            if std::mem::take(&mut self.wants.link) {
                edit.request_focus();
            }
            submit =
                edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        });
        if browse {
            self.pick(ui.ctx(), Pick::Torrent);
        }
        submit
    }

    /// The page for a new torrent.
    fn form(&mut self, ui: &mut egui::Ui) {
        let submit = self.source_field(ui);
        ui.horizontal(|ui| {
            ui.add_space(60. + GAP);
            let hint =
                "Paste a magnet link, choose a .torrent file, or drop files \
                 on this window.";
            ui.add(egui::Label::new(egui::RichText::new(hint).weak()).wrap());
        });
        if form_row(ui, "Save to", "Change…", |ui| {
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
        self.submit_buttons(ui, submit);
    }

    fn submit_buttons(&mut self, ui: &mut egui::Ui, mut submit: bool) {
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
