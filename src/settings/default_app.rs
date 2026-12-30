//! Keep the default-app check responsive across focus changes.

use crate::{
    controls::{work_button, Work},
    default_app::{self, Opens, Outcome},
    safety,
    theme::{colors, GAP_GROUP, LIST_ROW},
};
use eframe::egui::{self, RichText};
use std::sync::mpsc;

/// How far the system is with the question which app opens links.
#[derive(Default)]
pub(super) struct DefaultApp {
    opens: Option<Opens>,
    work: Work,
    /// Said under the button.
    message: String,
    answers: Option<mpsc::Receiver<Answer>>,
    focused: bool,
    refresh_pending: bool,
}

enum Answer {
    Now(Opens),
    Tried(anyhow::Result<Outcome>, Opens),
}

impl DefaultApp {
    fn ask(
        &mut self,
        ctx: &egui::Context,
        work: impl FnOnce() -> Answer + Send + 'static,
    ) {
        let (tell, answers) = mpsc::channel();
        self.answers = Some(answers);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tell.send(work());
            ctx.request_repaint();
        });
    }

    fn update(&mut self, ctx: &egui::Context) {
        self.update_with(ctx, default_app::now);
    }

    fn outcome(result: anyhow::Result<Outcome>, at: f64) -> (Work, String) {
        match result {
            Ok(Outcome::Done) => (Work::Ended { ok: true, at }, String::new()),
            Ok(Outcome::AskedSystem) => (
                Work::Idle,
                "Windows leaves this choice to you. In the page \
                 that opened, choose Bear Torrent for .torrent \
                 and MAGNET."
                    .into(),
            ),
            Err(e) => (
                Work::Ended { ok: false, at },
                safety::clean(&format!("{e:#}.")),
            ),
        }
    }

    fn update_with(
        &mut self,
        ctx: &egui::Context,
        check: impl FnOnce() -> Opens + Send + 'static,
    ) {
        self.observe_focus(ctx);
        if let Some(answers) = &self.answers {
            match answers.try_recv() {
                Ok(Answer::Now(opens)) => self.opens = Some(opens),
                Ok(Answer::Tried(result, opens)) => {
                    self.opens = Some(opens);
                    let at = ctx.input(|i| i.time);
                    (self.work, self.message) = Self::outcome(result, at);
                }
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.opens.get_or_insert_default();
                    self.work = Work::Idle;
                }
            }
            self.answers = None;
        }
        if self.refresh_pending || self.opens.is_none() {
            self.refresh_pending = false;
            self.ask(ctx, move || Answer::Now(check()));
        }
    }

    fn observe_focus(&mut self, ctx: &egui::Context) {
        // Keep a refresh requested while the previous system call is still
        // running.
        let focused = ctx.input(|i| i.focused);
        self.refresh_pending |= focused && !self.focused;
        self.focused = focused;
    }

    fn associations(&self, ui: &mut egui::Ui) {
        let p = colors(ui);
        egui::Grid::new("opens")
            .num_columns(2)
            .spacing([GAP_GROUP, 0.])
            .min_row_height(LIST_ROW)
            .show(ui, |ui| {
                let opens = self.opens;
                for (name, ours) in [
                    ("Magnet links", opens.map(|o| o.magnet)),
                    (".torrent files", opens.map(|o| o.torrent)),
                ] {
                    ui.label(name);
                    match ours {
                        Some(true) => {
                            ui.colored_label(p.pass, "✓ open with Bear Torrent")
                        }
                        Some(false) => ui.colored_label(
                            p.warn,
                            "⚠ do not open with Bear Torrent",
                        ),
                        None => ui.colored_label(p.idle, "◐ checking…"),
                    };
                    ui.end_row();
                }
            });
    }

    fn explain(&self, ui: &mut egui::Ui) {
        if !self.message.is_empty() {
            let text = RichText::new(&self.message).color(colors(ui).text);
            ui.add(egui::Label::new(text).wrap().selectable(true));
        } else if cfg!(windows) && self.work == Work::Idle {
            ui.weak(
                "Windows may open its Default apps page, where you confirm \
                 the choice.",
            );
        }
    }

    pub(super) fn show(&mut self, ui: &mut egui::Ui) {
        self.update(ui.ctx());
        self.associations(ui);
        ui.add_space(6.);
        let done = self.opens.is_some_and(Opens::all);
        if done && !matches!(self.work, Work::Ended { .. }) {
            self.message.clear();
            ui.weak("Bear Torrent is the default torrent app.");
            // Ends the outcome of an earlier click.
            self.work = Work::Idle;
            return;
        }
        let words = [
            "Make this the default torrent app",
            "Changing…",
            "Done",
            "Not changed",
        ];
        if work_button(ui, &mut self.work, self.opens.is_some(), words) {
            self.work = Work::Running;
            self.message.clear();
            self.ask(ui.ctx(), || {
                let result = default_app::become_default();
                Answer::Tried(result, default_app::now())
            });
        }
        self.explain(ui);
    }
}

#[cfg(test)]
fn assert_refreshed(app: &mut DefaultApp, ctx: &egui::Context) {
    use std::time::Duration;
    let refreshed = app
        .answers
        .take()
        .unwrap()
        .recv_timeout(Duration::from_secs(3))
        .unwrap();
    assert!(matches!(refreshed,Answer::Now(result) if result.all()));
    assert!(!app.refresh_pending);
    app.update_with(ctx, || panic!("duplicate query"));
    assert!(app.answers.is_none());
}

#[test]
fn default_app_refreshes_on_return_even_with_an_outstanding_query() {
    for busy in [false, true] {
        let ctx = egui::Context::default();
        let (tx, rx) = mpsc::channel();
        let mut app = DefaultApp {
            opens: Some(Default::default()),
            focused: true,
            answers: busy.then_some(rx),
            ..Default::default()
        };
        ctx.input_mut(|i| i.focused = false);
        app.update_with(&ctx, || panic!("unexpected query on focus loss"));
        assert!(!app.focused);
        ctx.input_mut(|i| i.focused = true);
        if busy {
            app.update_with(&ctx, || panic!("must wait for existing query"));
            assert!(app.refresh_pending);
            tx.send(Answer::Now(Opens::default())).unwrap();
        }
        app.update_with(&ctx, || Opens {
            magnet: true,
            torrent: true,
        });
        assert_refreshed(&mut app, &ctx);
    }
}
