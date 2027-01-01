//! The dialog that looks for an update, fetches it and hands over to it.

use super::*;
use crate::{
    update::{self, Job, Progress, Release, Step, Successor, Version},
    widgets::{open_page, size},
};
use anyhow::Result;
use tokio::sync::oneshot;

pub(super) struct Updates {
    engine: Engine,
    folder: PathBuf,
    stage: Stage,
}

enum Stage {
    Looking(Pending<Result<Option<Release>>>),
    Latest,
    Found(Release),
    Working(Work),
    Done(Version, Step),
    Failed(String),
}

struct Work {
    version: Version,
    progress: Arc<Progress>,
    job: Pending<Result<Step>>,
    /// Dropping this ends the download.
    _keep: oneshot::Sender<()>,
}

impl Work {
    fn installing(&self) -> bool {
        self.progress.installing.load(Ordering::Relaxed)
    }
}

/// What the user wants after this frame.
#[derive(Default)]
pub(super) struct Wish {
    pub close: bool,
    pub successor: Option<Successor>,
}

fn look(engine: &Engine, ctx: &egui::Context) -> Stage {
    let network = engine.network();
    Stage::Looking(Pending::from_future(ctx, update::check(network)))
}

fn reason(error: anyhow::Error) -> Stage {
    crate::diagnostics::error("update", &error);
    // The outermost words are written for the user.
    Stage::Failed(safety::clean(&error.to_string()))
}

/// The words, then the buttons. The first is the default.
type Text = (String, &'static str, Vec<(&'static str, bool)>);

fn found_text(release: &Release) -> Text {
    let title = format!("Bear Torrent {} is available.", release.version);
    match &release.package {
        Some(_) => (
            title,
            "It is downloaded from GitHub, checked and installed. Your \
             settings and downloads are kept.",
            vec![
                ("Download and install", true),
                ("What is new", true),
                ("Cancel", true),
            ],
        ),
        None => (
            title,
            "This copy was not installed by a setup or a package, so \
             download the new version yourself.",
            vec![("Open download page", true), ("Cancel", true)],
        ),
    }
}

fn done_text(version: Version, step: &Step) -> Text {
    match step {
        Step::Restart(_) => (
            format!("Bear Torrent {version} is installed."),
            "Restart to use it. Active downloads go on afterwards.",
            vec![("Restart now", true), ("Later", true)],
        ),
        Step::Close(_) => (
            format!("Bear Torrent {version} is ready."),
            "Bear Torrent closes, installs it and opens again. Active \
             downloads go on afterwards.",
            vec![("Install and restart", true), ("Cancel", true)],
        ),
        Step::Drag => (
            format!("The disk image of Bear Torrent {version} is open."),
            "Quit Bear Torrent, then drag the new one to Applications.",
            vec![("Quit now", true), ("Later", true)],
        ),
    }
}

fn working_text(work: &Work) -> Text {
    let version = work.version;
    let installing = work.installing();
    let title = if installing {
        format!("Installing Bear Torrent {version}…")
    } else {
        format!("Downloading Bear Torrent {version}…")
    };
    let text = if installing && cfg!(target_os = "linux") {
        "Your system may ask for an administrator's password."
    } else {
        ""
    };
    (title, text, vec![("Cancel", !installing)])
}

impl Stage {
    fn text(&self) -> Text {
        match self {
            Self::Looking(_) => (
                "Looking for a newer version…".into(),
                "",
                vec![("Cancel", true)],
            ),
            Self::Latest => (
                "This is the latest version.".into(),
                "",
                vec![("Close", true)],
            ),
            Self::Found(release) => found_text(release),
            Self::Working(work) => working_text(work),
            Self::Done(version, step) => done_text(*version, step),
            Self::Failed(why) => (
                why.clone(),
                "",
                vec![
                    ("Try again", true),
                    ("Open download page", true),
                    ("Close", true),
                ],
            ),
        }
    }
}

impl Updates {
    pub(super) fn new(
        engine: Engine,
        data: PathBuf,
        ctx: &egui::Context,
    ) -> Self {
        Self {
            stage: look(&engine, ctx),
            engine,
            folder: data.join(FOLDER),
        }
    }

    fn begin(&mut self, release: Release, ctx: &egui::Context) {
        let progress = Arc::new(Progress::default());
        let (keep, cancel) = oneshot::channel();
        let version = release.version;
        let job = Job {
            network: self.engine.network(),
            release,
            folder: self.folder.clone(),
            progress: progress.clone(),
        };
        self.stage = Stage::Working(Work {
            version,
            progress,
            job: Pending::from_future(ctx, job.run(cancel)),
            _keep: keep,
        });
    }

    fn poll(&mut self, ctx: &egui::Context) {
        let next = match &self.stage {
            Stage::Looking(job) => job.poll(ctx).map(|result| match result {
                Ok(Ok(None)) => Stage::Latest,
                Ok(Ok(Some(release))) => Stage::Found(release),
                Ok(Err(error)) => reason(error),
                Err(stopped) => Stage::Failed(stopped.into()),
            }),
            Stage::Working(work) => {
                work.job.poll(ctx).map(|result| match result {
                    Ok(Ok(step)) => Stage::Done(work.version, step),
                    Ok(Err(error)) => reason(error),
                    Err(stopped) => Stage::Failed(stopped.into()),
                })
            }
            _ => None,
        };
        if let Some(next) = next {
            self.stage = next;
        }
    }

    /// Act on the button with this number.
    fn choose(&mut self, button: usize, ctx: &egui::Context) -> Wish {
        let close = Wish {
            close: true,
            ..Default::default()
        };
        match (&self.stage, button) {
            (Stage::Found(release), 0) if release.package.is_some() => {
                self.begin(release.clone(), ctx);
                Wish::default()
            }
            (Stage::Found(release), 1) if release.package.is_some() => {
                self.open_page();
                Wish::default()
            }
            (Stage::Found(_), 0) | (Stage::Failed(_), 1) => Wish {
                close: self.open_page(),
                ..Default::default()
            },
            (Stage::Failed(_), 0) => {
                self.stage = look(&self.engine, ctx);
                Wish::default()
            }
            (Stage::Done(_, step), 0) => take_over(step, ctx),
            _ => close,
        }
    }

    fn open_page(&mut self) -> bool {
        let opened = open_page(update::PAGE);
        if !opened {
            self.stage = Stage::Failed("Could not open your browser.".into());
        }
        opened
    }

    fn words(&self, ui: &mut egui::Ui, title: &str, text: &str) {
        // Selectable, so that a reason for failing can be copied.
        ui.add(egui::Label::new(bold(title, BODY)).selectable(true));
        if !text.is_empty() {
            ui.label(text);
        }
        if let Stage::Working(work) = &self.stage {
            work_progress(ui, work);
        }
        let version = Version::current();
        ui.weak(format!("You have Bear Torrent {version}."));
    }

    /// Returns the button that was chosen, and whether to stay open.
    fn draw(&self, ctx: &egui::Context) -> (Option<usize>, bool) {
        let (title, text, buttons) = self.stage.text();
        let mut clicked = None;
        let dismissed = dialog(ctx, "Updates", 400., |ui| {
            self.words(ui, &title, text);
            ui.add_space(6.);
            let why = "An installation cannot be stopped.";
            clicked = dialog_buttons_why(ui, &buttons, why);
            if clicked.is_none() && buttons[0].1 && enter(ui, None) {
                clicked = Some(0);
            }
        });
        // A click beside the dialog must not end a download, and nothing
        // ends an installation.
        let open = match &self.stage {
            Stage::Working(work) => {
                work.installing() || dismissed != Some(Dismiss::Asked)
            }
            _ => dismissed.is_none(),
        };
        (clicked, open)
    }

    pub(super) fn show(&mut self, ctx: &egui::Context) -> Wish {
        self.poll(ctx);
        let (clicked, open) = self.draw(ctx);
        if let Some(button) = clicked {
            return self.choose(button, ctx);
        }
        Wish {
            close: !open,
            successor: None,
        }
    }
}

fn take_over(step: &Step, ctx: &egui::Context) -> Wish {
    let successor = match step {
        Step::Restart(next) | Step::Close(next) => Some(next.clone()),
        Step::Drag => {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            None
        }
    };
    Wish {
        close: true,
        successor,
    }
}

fn work_progress(ui: &mut egui::Ui, work: &Work) {
    let done = work.progress.done.load(Ordering::Relaxed);
    let total = work.progress.total.load(Ordering::Relaxed);
    let wide = egui::vec2(ui.available_width(), 6.);
    let (bar, _) = ui.allocate_exact_size(wide, egui::Sense::hover());
    let part = done as f32 / total as f32;
    progress(ui, bar, part, colors(ui).accent);
    if total > 0 {
        ui.label(format!("{} of {}", size(done), size(total)));
    } else {
        ui.label("Connecting…");
    }
}

/// Beside the settings. Only updates are kept in it.
pub(super) const FOLDER: &str = "update";

#[cfg(test)]
mod tests;
