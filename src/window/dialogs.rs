//! Modal UI for settings, help and exit confirmation.

use super::{updates::Updates, *};

/// What lies over the window.
#[derive(Default)]
pub(super) enum Dialog {
    #[default]
    None,
    Settings(Box<Settings>),
    Help,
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
            Dialog::Help => help(ctx),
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

/// Both return true when they close.
fn help(ctx: &egui::Context) -> bool {
    let mut close = false;
    let title = "How to use Bear Torrent";
    let dismissed = dialog(ctx, title, 460., |ui| {
        for (i, step) in [
            "Connect your VPN. Without one nothing downloads, unless you \
             allow it in Settings.",
            "Click a magnet link in your browser, or add a link or a .torrent \
             file here.",
            "Look at the files, untick what you do not want, and choose Start \
             download.",
            "When it is done, choose Open folder.",
        ]
        .into_iter()
        .enumerate()
        {
            ui.label(format!("{}.  {step}", i + 1));
        }
        ui.add_space(6.);
        ui.weak(
            "If a download finds no peers for a long time, nobody may be \
             sharing it now. Every command is in the menus, with its keys.",
        );
        ui.add_space(6.);
        close =
            dialog_buttons(ui, &[("Close", true)]).is_some() || enter(ui, None);
    });
    close || dismissed.is_some()
}

fn about(ctx: &egui::Context) -> bool {
    let mut close = false;
    let dismissed = dialog(ctx, "About Bear Torrent", 380., |ui| {
        let version = concat!("Bear Torrent ", env!("CARGO_PKG_VERSION"));
        ui.label(bold(version, BODY));
        ui.label("Downloads torrents, through your VPN.");
        ui.weak(
            "Free software under the GNU GPL, version 3, without any warranty.",
        );
        ui.add_space(6.);
        close =
            dialog_buttons(ui, &[("Close", true)]).is_some() || enter(ui, None);
    });
    close || dismissed.is_some()
}
