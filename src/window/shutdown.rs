//! Close only after the writer acknowledges the final snapshot or the user opts
//! out.

use super::*;
use std::time::Instant;

pub(super) enum Shutdown {
    Idle,
    Saving {
        reply: mpsc::Receiver<anyhow::Result<()>>,
        started: Instant,
    },
    Failed(String),
    Allowed,
}

impl Shutdown {
    pub(super) fn idle(&self) -> bool {
        matches!(self, Self::Idle)
    }
}

impl Client {
    pub(super) fn request_close(&mut self, ctx: &egui::Context) -> bool {
        if !self.shutdown.idle() {
            return matches!(self.shutdown, Shutdown::Allowed);
        }
        if !self.may_close() {
            return false;
        }
        if self.store.is_none() {
            return true;
        }
        self.begin_flush(ctx);
        false
    }

    /// Close without asking, because the user just agreed to it, and start
    /// the updated program afterwards.
    pub(super) fn hand_over(
        &mut self,
        successor: crate::update::Successor,
        ctx: &egui::Context,
    ) {
        crate::update::succeed(Some(successor));
        self.closing = Closing::Agreed;
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    pub(super) fn keep_open(&mut self) {
        self.shutdown = Shutdown::Idle;
        self.closing = Closing::No;
        crate::update::succeed(None);
    }

    fn begin_flush(&mut self, ctx: &egui::Context) {
        self.closing = Closing::No;
        self.update(true);
        let Some(store) = &self.store else { return };
        self.shutdown = match store.request_flush() {
            Ok(reply) => Shutdown::Saving {
                reply,
                started: Instant::now(),
            },
            Err(error) => Shutdown::Failed(error.to_string()),
        };
        ctx.request_repaint();
    }

    fn finish_close(&mut self, ctx: &egui::Context) {
        self.shutdown = Shutdown::Allowed;
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    pub(super) fn poll_shutdown(&mut self, ctx: &egui::Context) {
        let Shutdown::Saving { reply, .. } = &self.shutdown else {
            return;
        };
        match reply.try_recv() {
            Ok(Ok(())) => self.finish_close(ctx),
            Ok(Err(error)) => {
                self.shutdown =
                    Shutdown::Failed(safety::clean(&format!("{error:#}")))
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.shutdown =
                    Shutdown::Failed("The list writer stopped.".into());
            }
            Err(mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(50))
            }
        }
    }

    fn pending_desktop(&mut self, ui: &mut egui::Ui) {
        if self.startup.is_some() {
            ui.label("Opening the download list…");
        } else {
            ui.label("Waiting for the file chooser…");
            if ui.button("Return to Bear Torrent").clicked() {
                self.picker = None;
            }
        }
    }

    fn saving_status(&mut self, ui: &mut egui::Ui) {
        ui.add_space(24.);
        let allow_discard = match &self.shutdown {
            Shutdown::Idle => {
                self.pending_desktop(ui);
                return;
            }
            Shutdown::Allowed => return,
            Shutdown::Saving { started, .. } => {
                ui.label("Saving the download list…");
                started.elapsed() >= Duration::from_secs(5)
            }
            Shutdown::Failed(message) => {
                ui.label(bold("Could not save the download list.", BODY));
                ui.add(egui::Label::new(message).selectable(true));
                true
            }
        };
        self.close_actions(ui, allow_discard);
    }

    fn close_actions(&mut self, ui: &mut egui::Ui, allow_discard: bool) {
        if allow_discard {
            ui.label(
                "If you close now, recent changes to the download list \
                     may be lost.",
            );
        }
        ui.add_space(8.);
        ui.horizontal_wrapped(|ui| {
            let failed = matches!(self.shutdown, Shutdown::Failed(_));
            if failed && ui.button("Retry").clicked() {
                self.begin_flush(ui.ctx());
            } else if ui.button("Keep open").clicked() {
                self.keep_open();
            } else if allow_discard
                && ui.button("Close without saving").clicked()
            {
                self.finish_close(ui.ctx());
            }
        });
    }

    /// Keep drawing while waiting and prevent edits to a list being restored or
    /// flushed.
    pub(super) fn show_blocking_status(&mut self, ui: &mut egui::Ui) -> bool {
        if self.shutdown.idle()
            && self.startup.is_none()
            && self.picker.is_none()
        {
            return false;
        }
        egui::CentralPanel::default().show(ui, |ui| {
            self.saving_status(ui);
        });
        self.close_question(ui.ctx());
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::window::tests::{client, draw};

    async fn await_reply(c: &mut Client, ctx: &egui::Context) {
        tokio::time::timeout(Duration::from_secs(5), async {
            while matches!(c.shutdown, Shutdown::Saving { .. }) {
                c.poll_shutdown(ctx);
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn a_stalled_or_disconnected_writer_does_not_close_the_window() {
        let ctx = egui::Context::default();
        let mut c = client(None, &[]);
        let (sender, reply) = mpsc::channel();
        c.shutdown = Shutdown::Saving {
            reply,
            started: Instant::now(),
        };
        c.poll_shutdown(&ctx);
        assert!(!c.request_close(&ctx));
        draw(&mut c);
        drop(sender);
        c.poll_shutdown(&ctx);
        assert!(matches!(c.shutdown, Shutdown::Failed(_)));
        assert!(!c.request_close(&ctx));
        draw(&mut c);
    }

    #[tokio::test]
    async fn failed_exit_save_can_be_retried_before_allowing_close() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("list");
        let offline = tmp.path().join("offline");
        let ctx = egui::Context::default();
        let mut c = client(Some(Store::new(dir.clone()).unwrap()), &[]);
        c.items.push(Item::fake(1, Phase::Paused, false));
        std::fs::rename(&dir, &offline).unwrap();
        assert!(!c.request_close(&ctx));
        await_reply(&mut c, &ctx).await;
        assert!(matches!(c.shutdown, Shutdown::Failed(_)));
        std::fs::rename(&offline, &dir).unwrap();
        c.begin_flush(&ctx);
        assert!(!c.request_close(&ctx));
        await_reply(&mut c, &ctx).await;
        assert!(c.request_close(&ctx));
        let restored = c.store.as_ref().unwrap().restore().unwrap();
        assert_eq!(restored.items.len(), 1);
        assert!(!restored.items[0].should_go_on());
    }
}
