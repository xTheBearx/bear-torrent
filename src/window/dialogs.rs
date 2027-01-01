//! Modal UI for settings, help and exit confirmation.

use super::{updates::Updates, *};

/// What lies over the window.
#[derive(Default)]
pub(super) enum Dialog {
    #[default]
    None,
    Settings(Box<Settings>),
    About,
    Updates(Box<Updates>),
}

impl Client {
    fn closing_message(&self, ui: &mut egui::Ui) {
        if self.store.is_none() {
            ui.label(
                "The download list is unavailable. Changes will be lost \
                     when you close.",
            );
        } else {
            ui.label(
                "Bear Torrent will save the list before closing. Active \
                     downloads resume next time you open the app.",
            );
        }
    }

    pub(super) fn close_question(&mut self, ctx: &egui::Context) {
        if self.closing != Closing::Asking {
            return;
        }
        if !self.unfinished() {
            self.closing = Closing::No;
            return;
        }
        let title = "Close during a download?";
        let dismissed = dialog(ctx, title, 360., |ui| {
            self.closing_message(ui);
            ui.add_space(6.);
            let clicked = dialog_buttons(
                ui,
                &[("Stop and close", true), ("Cancel", true)],
            );
            if clicked == Some(0) || enter(ui, None) {
                self.closing = Closing::Agreed;
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            } else if clicked == Some(1) {
                self.closing = Closing::No;
            }
        });
        if dismissed.is_some() && self.closing == Closing::Asking {
            self.closing = Closing::No;
        }
    }

    pub(super) fn dialogs(&mut self, ctx: &egui::Context) {
        let mut successor = None;
        let close = match &mut self.dialog {
            Dialog::None => return,
            Dialog::Settings(settings) => {
                let result = settings.show(ctx);
                if let Some(values) = result.apply {
                    self.apply(values, ctx);
                }
                result.close
            }
            Dialog::About => about(ctx),
            Dialog::Updates(updates) => {
                let wish = updates.show(ctx);
                successor = wish.successor;
                wish.close
            }
        };
        if close {
            self.dialog = Dialog::None;
        }
        if let Some(successor) = successor {
            self.hand_over(successor, ctx);
        }
    }
}

/// Returns true when it closes.
fn about(ctx: &egui::Context) -> bool {
    let mut close = false;
    let dismissed = dialog(ctx, "About Bear Torrent", 380., |ui| {
        ui.label(bold(release::build(), BODY));
        ui.label("Downloads torrents, through your VPN.");
        ui.weak(
            "Free software under the GNU GPL, version 3, without any warranty.",
        );
        release::release_notes(ui);
        release::details(ui);
        ui.add_space(GAP);
        close =
            dialog_buttons(ui, &[("Close", true)]).is_some() || enter(ui, None);
    });
    close || dismissed.is_some()
}
