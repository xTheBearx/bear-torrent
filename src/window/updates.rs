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
    Looking(Lookup),
    Latest,
    Found(Release),
    Working(Work),
    Done(Version, Step),
    Failed(String),
}

struct Lookup {
    job: Pending<Result<Option<Release>>>,
    _keep: oneshot::Sender<()>,
}

struct Work {
    version: Version,
    progress: Arc<Progress>,
    job: Pending<Result<Step>>,
    /// Dropping this ends the download.
    _keep: oneshot::Sender<()>,
}

impl Drop for Work {
    fn drop(&mut self) {
        // The dialog can also disappear on shutdown during the final sync.
        self.progress.cancel();
    }
}

impl Work {
    fn checking_file(&self) -> bool {
        let total = self.progress.total.load(Ordering::Relaxed);
        total > 0 && self.progress.done.load(Ordering::Relaxed) >= total
    }

    fn installing(&self) -> bool {
        self.progress.installing()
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
    let (keep, cancel) = oneshot::channel();
    let job = Pending::from_future(ctx, async move {
        tokio::select! {
            biased;
            _ = cancel => anyhow::bail!("Cancelled."),
            result = update::check(network) => result,
        }
    });
    Stage::Looking(Lookup { job, _keep: keep })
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
            "Publisher signature verified. Bear Torrent checks the download \
             against the signed checksum before installing.",
            vec![
                ("Download and install", true),
                ("Release notes", true),
                ("Cancel", true),
            ],
        ),
        None => (
            title,
            "This copy needs a manual update. Open the release notes in \
             your browser to find the downloads.",
            vec![("Release notes", true), ("Cancel", true)],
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
            "Download verified. Bear Torrent closes, installs the update \
             and opens again. Active downloads resume afterwards.",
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
    } else if work.checking_file() {
        format!("Verifying Bear Torrent {version}…")
    } else {
        format!("Downloading Bear Torrent {version}…")
    };
    let text = if installing && cfg!(target_os = "linux") {
        "Download verified. Your system may ask for an administrator \
         password."
    } else if installing {
        "Download verified."
    } else {
        "The file must match the signed checksum."
    };
    (title, text, vec![("Cancel", !installing)])
}

impl Stage {
    fn text(&self) -> Text {
        match self {
            Self::Looking(_) => (
                "Checking for updates…".into(),
                "Looking for a release on GitHub through your chosen network.",
                vec![("Cancel", true)],
            ),
            Self::Latest => (
                "No newer release is available.".into(),
                "",
                vec![("Close", true), ("Release notes", true)],
            ),
            Self::Found(release) => found_text(release),
            Self::Working(work) => working_text(work),
            Self::Done(version, step) => done_text(*version, step),
            Self::Failed(why) => (
                format!("Update failed. {why}"),
                "Try again to check the release and its signature.",
                vec![("Try again", true), ("Close", true)],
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
            Stage::Looking(check) => {
                check.job.poll(ctx).map(|result| match result {
                    Ok(Ok(None)) => Stage::Latest,
                    Ok(Ok(Some(release))) => Stage::Found(release),
                    Ok(Err(error)) => reason(error),
                    Err(stopped) => Stage::Failed(stopped.into()),
                })
            }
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
                self.notes(release.version)
            }
            (Stage::Found(release), 0) => self.notes(release.version),
            (Stage::Latest, 1) => self.notes(Version::current()),
            (Stage::Working(work), _) => Wish {
                close: work.progress.cancel(),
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

    fn notes(&mut self, version: Version) -> Wish {
        if !open_page(&release::notes(version)) {
            self.stage = Stage::Failed("Could not open your browser.".into());
        }
        Wish::default()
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
        ui.weak(format!("Running {}", release::build()));
        if !matches!(self.stage, Stage::Working(_) | Stage::Looking(_)) {
            release::details(ui);
        }
    }

    /// Returns the button that was chosen, and whether to stay open.
    fn draw(&self, ctx: &egui::Context) -> (Option<usize>, bool) {
        let (title, text, buttons) = self.stage.text();
        let mut clicked = None;
        let dismissed = dialog(ctx, "Updates", 400., |ui| {
            self.words(ui, &title, text);
            ui.add_space(GAP);
            let why = "An installation cannot be stopped.";
            clicked = dialog_buttons_why(ui, &buttons, why);
            if clicked.is_none() && buttons[0].1 && enter(ui, None) {
                clicked = Some(0);
            }
        });
        // Only explicit dismissal takes the same path as the Cancel button.
        if matches!(self.stage, Stage::Working(_)) {
            if dismissed == Some(Dismiss::Asked) {
                clicked = Some(0);
            }
            return (clicked, true);
        }
        (clicked, dismissed.is_none())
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
    if total == 0 {
        if done == 0 {
            ui.label("Connecting…");
        } else {
            ui.label(format!("{} downloaded", size(done)));
        }
        return;
    }
    let wide = egui::vec2(ui.available_width(), GAP);
    let (bar, _) = ui.allocate_exact_size(wide, egui::Sense::hover());
    let part = done.min(total) as f32 / total as f32;
    progress(ui, bar, part, colors(ui).accent);
    ui.label(format!("{} of {}", size(done), size(total)));
}

/// Beside the settings. Only updates are kept in it.
pub(super) const FOLDER: &str = "update";

#[cfg(test)]
mod tests;
