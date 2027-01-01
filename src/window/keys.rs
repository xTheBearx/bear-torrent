//! Keyboard shortcuts, Esc and zoom.

use super::{help, *};

/// The commands whose keys work wherever the keyboard is.
fn everywhere() -> Vec<Command> {
    vec![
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
        Command::Appearance(Appearance::Normal),
        Command::Appearance(Appearance::Larger),
        Command::Appearance(Appearance::Smaller),
    ]
}

impl Client {
    pub(super) fn dispatch_shortcuts(
        &mut self,
        ctx: &egui::Context,
        free: bool,
    ) {
        let mut commands = everywhere();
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
        // Ctrl and = is where Ctrl and + is on many keyboards.
        let plus = egui::gui_zoom::kb_shortcuts::ZOOM_IN_SECONDARY;
        if ctx.input_mut(|i| i.consume_shortcut(&plus)) {
            self.run(Command::Appearance(Appearance::Larger), ctx);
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
            // The toolkit has taken the keyboard from the field by now.
            self.escape(focus.or(self.wants.had), free);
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
mod tests {
    use super::*;
    use crate::window::tests::client;

    fn frame(c: &mut Client, ctx: &egui::Context, key: Option<Key>) {
        let events = key.map(|key| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        });
        let input = egui::RawInput {
            events: events.into_iter().collect(),
            ..Default::default()
        };
        ctx.run_ui(input, |ui| c.window(ui))
            .drop_without_applying_deltas();
    }

    fn type_then_escape(c: &mut Client) {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        for _ in 0..3 {
            frame(c, &ctx, None);
        }
        frame(c, &ctx, Some(Key::Escape));
    }

    #[tokio::test]
    async fn escape_empties_the_filter_first() {
        let mut c = client(None, &[]);
        c.page = Page::List;
        c.table.filter = "abc".into();
        c.wants.filter = true;
        type_then_escape(&mut c);
        assert_eq!(c.table.filter, "");
    }

    #[tokio::test]
    async fn escape_empties_the_help_search_before_leaving_help() {
        let mut c = client(None, &[]);
        c.page = Page::Help;
        c.help.search = "vpn".into();
        c.wants.filter = true;
        type_then_escape(&mut c);
        assert_eq!((c.help.search.as_str(), c.page), ("", Page::Help));
    }
}
