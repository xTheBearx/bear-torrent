//! Desktop jobs. All paths and native dialog results are resolved outside a
//! frame.

use super::*;
use crate::{diagnostics, list::Restored};

pub(super) enum Pick {
    Torrent,
    Folder,
}

pub(super) struct Startup {
    folder: PathBuf,
    /// The chosen folder, when it is not there now.
    away: Option<PathBuf>,
    storage: anyhow::Result<Option<(Store, Restored)>>,
}

impl Startup {
    fn load(previous: PathBuf, data: Option<PathBuf>) -> Self {
        if let Some(directory) = &data {
            crate::update::clean_up(&directory.join(updates::FOLDER));
        }
        let (folder, away) = usable_folder(previous);
        let storage = data
            .map(|directory| {
                let store = Store::new(directory.join("transfers"))?;
                let restored = store.restore()?;
                Ok((store, restored))
            })
            .transpose();
        Self {
            folder,
            away,
            storage,
        }
    }
}

/// The folder to use now, and the chosen one if that is another.
fn usable_folder(chosen: PathBuf) -> (PathBuf, Option<PathBuf>) {
    let usual = preferences::default_folder();
    // The usual one is made by the first download.
    if chosen.is_dir() || chosen == usual {
        return (chosen, None);
    }
    let away = (!chosen.as_os_str().is_empty()).then_some(chosen);
    (usual, away)
}

impl Client {
    pub fn begin_loading(
        &mut self,
        data: Option<PathBuf>,
        ctx: &egui::Context,
    ) {
        redraw::on_change(ctx, self.engine.network());
        if let Some(directory) = data.as_ref() {
            diagnostics::start(directory.clone());
        }
        self.data_directory = data.clone();
        let previous = self.folder.clone();
        self.startup =
            Some(Pending::start(ctx, move || Startup::load(previous, data)));
    }

    fn restore_items(
        &mut self,
        store: Store,
        restored: Restored,
        ctx: &egui::Context,
    ) {
        redraw::on_change(ctx, store.warnings());
        self.store = Some(store);
        self.items = restored.items;
        if let Some(error) = restored.first_error {
            self.kept.warning = Some(format!(
                "Could not restore {} saved {}. {}",
                restored.skipped,
                if restored.skipped == 1 {
                    "transfer"
                } else {
                    "transfers"
                },
                safety::clean(&format!("{error:#}"))
            ));
        }
        // A link from launch or another window takes precedence over
        // the list.
        if !self.items.is_empty()
            && self.source.is_empty()
            && self.page == Page::Add
        {
            self.page = Page::List;
        }
        self.go_on(ctx);
    }

    fn loaded(&mut self, startup: Startup, ctx: &egui::Context) {
        self.folder = startup.folder;
        self.kept.away = startup.away;
        if let Some(away) = &self.kept.away {
            self.notice = format!(
                "“{}” is not available, so new downloads go to the usual \
                 folder for now.",
                safety::clean(&away.display().to_string())
            );
        }
        match startup.storage {
            Ok(Some((store, restored))) => {
                self.restore_items(store, restored, ctx);
            }
            Err(error) => {
                diagnostics::error("open download list", &error);
                self.kept.warning = Some(format!(
                    "Could not open the download list. Changes will not be \
                     saved. {}",
                    safety::clean(&format!("{error:#}"))
                ));
            }
            // list_warning explains that this session has no store.
            Ok(None) => {}
        }
    }

    pub(super) fn pick(&mut self, ctx: &egui::Context, kind: Pick) {
        if self.picker.is_some() {
            return;
        }
        // Let rfd start the platform dialog on the event thread (required on
        // macOS).
        let dialog = rfd::AsyncFileDialog::new();
        let pending = match kind {
            Pick::Torrent => {
                let file =
                    dialog.add_filter("Torrent", &["torrent"]).pick_file();
                Pending::from_future(ctx, async move {
                    file.await.map(|f| f.path().to_owned())
                })
            }
            Pick::Folder => {
                let folder = dialog.pick_folder();
                Pending::from_future(ctx, async move {
                    folder.await.map(|f| f.path().to_owned())
                })
            }
        };
        self.picker = Some((kind, pending));
    }

    pub(super) fn show_folder(&mut self, ctx: &egui::Context, folder: PathBuf) {
        if self.opening.is_none() {
            self.opening = Some(Pending::start(ctx, move || {
                folder.is_dir() && open_folder(&folder)
            }));
        }
    }

    fn poll_picker(&mut self, ctx: &egui::Context) {
        let Some((kind, job)) = &self.picker else {
            return;
        };
        let Some(result) = job.poll(ctx) else {
            return;
        };
        match result {
            Ok(Some(path)) => match kind {
                Pick::Torrent => self.source = path.display().to_string(),
                Pick::Folder => {
                    self.folder = path;
                    self.kept.away = None;
                }
            },
            Ok(None) => {}
            Err(reason) => self.notice = reason.into(),
        }
        self.picker = None;
    }

    pub(super) fn poll_desktop(&mut self, ctx: &egui::Context) {
        if let Some(result) =
            self.startup.as_ref().and_then(|job| job.poll(ctx))
        {
            self.startup = None;
            match result {
                Ok(startup) => self.loaded(startup, ctx),
                Err(reason) => {
                    self.folder = PathBuf::from("./Bear Torrent");
                    self.notice = reason.into();
                }
            }
        }
        self.poll_picker(ctx);
        if let Some(result) =
            self.opening.as_ref().and_then(|job| job.poll(ctx))
        {
            self.opening = None;
            if result != Ok(true) {
                self.notice = "Could not open the folder.".into();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::window::tests::client;

    async fn settle(c: &mut Client, ctx: &egui::Context) {
        tokio::time::timeout(Duration::from_secs(5), async {
            while c.picker.is_some() || c.startup.is_some() {
                c.poll_desktop(ctx);
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn partial_startup_keeps_links_and_reports_skipped_rows() {
        let ctx = egui::Context::default();
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("transfers");
        let store = Store::new(dir.clone()).unwrap();
        Item::fake(1, Phase::Paused, false)
            .sync(Some(&store), true)
            .unwrap();
        store.flush().unwrap();
        drop(store);
        let invalid = dir.join("broken.json");
        std::fs::write(&invalid, "{").unwrap();
        let mut c = client(None, &["launch.torrent"]);
        let data = tmp.path().to_owned();
        c.startup = Some(Pending::start(&ctx, move || {
            Startup::load(data.clone(), Some(data))
        }));
        c.open(vec!["next.torrent".into()]);
        settle(&mut c, &ctx).await;
        assert_eq!(c.folder, tmp.path());
        assert_eq!(c.items.len(), 1);
        assert!(c.list_warning().is_some());
        assert_eq!(c.page, Page::Add);
        assert_eq!(c.source, "launch.torrent");
        c.next_link();
        assert_eq!(c.source, "next.torrent");
        assert!(invalid.is_file());
    }

    #[test]
    fn a_folder_that_is_away_is_remembered() {
        let tmp = tempfile::tempdir().unwrap();
        let gone = tmp.path().join("drive");
        let (used, away) = usable_folder(gone.clone());
        assert_ne!(used, gone);
        assert_eq!(away, Some(gone));
        assert_eq!(usable_folder(tmp.path().into()).1, None);
        assert_eq!(usable_folder(PathBuf::new()).1, None);
    }

    #[tokio::test]
    async fn picker_cancel_keeps_input_and_new_selection_changes_only_its_field(
    ) {
        let ctx = egui::Context::default();
        let mut c = client(None, &["first.torrent"]);
        c.picker =
            Some((Pick::Torrent, Pending::from_future(&ctx, async { None })));
        settle(&mut c, &ctx).await;
        assert_eq!(c.source, "first.torrent");
        c.picker = Some((
            Pick::Folder,
            Pending::from_future(&ctx, async { Some("out".into()) }),
        ));
        settle(&mut c, &ctx).await;
        assert_eq!(c.folder, PathBuf::from("out"));
        assert_eq!(c.source, "first.torrent");
        c.picker = Some((
            Pick::Torrent,
            Pending::from_future(&ctx, async { Some("second.torrent".into()) }),
        ));
        settle(&mut c, &ctx).await;
        assert_eq!(c.folder, PathBuf::from("out"));
        assert_eq!(c.source, "second.torrent");
    }
}
