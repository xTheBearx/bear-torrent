//! Queue, duplicate ownership and persistence of the download list.

use super::*;

fn teller(
    ctx: &egui::Context,
    focused: &Arc<AtomicBool>,
) -> impl FnOnce(News) + Send + 'static {
    let (ctx, focused) = (ctx.clone(), focused.clone());
    move |news| {
        if !focused.load(Ordering::Relaxed) {
            let flash = egui::UserAttentionType::Informational;
            ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(
                flash,
            ));
            notify::show(news);
        }
    }
}

/// Resolve each torrent once, before any transfer can write its saved record.
/// An accepted transfer wins over a pending review regardless of arrival order.
/// Resolve redirects after the pass so even three matching rows have one owner.
pub(super) fn duplicates<K: Copy + Eq + std::hash::Hash>(
    rows: impl Iterator<Item = (K, u64, bool)>,
) -> HashMap<u64, u64> {
    let mut owners: HashMap<K, (u64, bool)> = HashMap::new();
    let mut replaced = Vec::new();
    for (hash, id, started) in rows {
        owners
            .entry(hash)
            .and_modify(|owner| {
                let duplicate = if started && !owner.1 {
                    std::mem::replace(owner, (id, started)).0
                } else {
                    id
                };
                replaced.push((duplicate, hash));
            })
            .or_insert((id, started));
    }
    replaced
        .into_iter()
        .map(|(id, hash)| (id, owners[&hash].0))
        .collect()
}

impl Client {
    pub(super) fn item(&mut self, id: u64) -> Option<&mut Item> {
        self.items.iter_mut().find(|i| i.id == id)
    }

    /// Offer links to the user. Nothing connects until they agree.
    pub(super) fn open(&mut self, links: Vec<String>) {
        self.waiting
            .extend(links.into_iter().filter(|l| !l.is_empty()));
        // One that is being typed or reviewed stays.
        let busy = match self.page {
            Page::Add => !self.source.trim().is_empty(),
            Page::Item(id) => self
                .item(id)
                .is_some_and(|i| i.progress().phase() == Phase::Review),
            _ => false,
        };
        if !busy {
            self.next_link();
        }
    }

    pub(super) fn next_link(&mut self) {
        if let Some(link) = self.waiting.pop_front() {
            self.source = link;
            self.wants.link = false;
            self.page = Page::Add;
        }
    }

    pub(super) fn start(&mut self, id: u64, ctx: &egui::Context) {
        let (engine, tell) = (self.engine.clone(), teller(ctx, &self.focused));
        if let Some(item) = self.item(id) {
            item.start(&engine, tell);
            if let Some(task) = &item.task {
                redraw::on_change(ctx, task.progress.clone());
            }
        }
    }

    /// Continue what was running when the app closed.
    pub(super) fn go_on(&mut self, ctx: &egui::Context) {
        let ids: Vec<_> = self
            .items
            .iter()
            .filter(|i| i.should_go_on())
            .map(|i| i.id)
            .collect();
        for id in ids {
            self.start(id, ctx);
        }
    }

    pub(super) fn add(&mut self, ctx: &egui::Context) {
        let Some(id) = self
            .items
            .iter()
            .map(|i| i.id)
            .max()
            .unwrap_or(0)
            .checked_add(1)
        else {
            self.notice =
                "The download list has an invalid order. Check your saved \
                 records."
                    .into();
            return;
        };
        let job = Job {
            input: std::mem::take(&mut self.source),
            folder: self.folder.clone(),
            seed: self.seed,
            accepted: None,
            expect_files: false,
            peer: None,
        };
        self.items.push(Item::new(id, job));
        self.table.select(id);
        self.start(id, ctx);
        self.page = Page::Item(id);
    }

    pub(super) fn remove(&mut self, id: u64) {
        if let Some(at) = self.items.iter().position(|i| i.id == id) {
            if let Err(error) =
                self.items.remove(at).remove(self.store.as_ref())
            {
                self.notice =
                    format!("Could not remove the saved transfer. {error}");
            }
        }
        if self.page == Page::Item(id) {
            self.page = Page::List;
        }
    }

    /// Keep the list and its copy on disk up to date.
    pub(super) fn update(&mut self, last: bool) {
        let replaced = duplicates(self.items.iter_mut().filter_map(|item| {
            let started = item.observe();
            Some((item.hash.as_deref()?, item.id, started))
        }));
        if !replaced.is_empty() {
            // Dropping a duplicate must never remove the owner's saved files.
            self.items.retain(|item| !replaced.contains_key(&item.id));
            if let Page::Item(id) = self.page {
                if let Some(&owner) = replaced.get(&id) {
                    self.table.select(owner);
                    self.page = Page::Item(owner);
                }
            }
            self.notice = "This torrent is already in your list.".into();
        }
        for item in self.items.iter_mut().filter(|item| item.hash.is_some()) {
            if let Err(e) = item.sync(self.store.as_ref(), last) {
                self.notice = format!(
                    "The list could not be saved: {}",
                    safety::clean(&format!("{e:#}"))
                );
            }
        }
    }

    /// This warning stays visible across page changes, including after Remove.
    pub(super) fn list_warning(&self) -> Option<String> {
        match &self.store {
            None if self.kept.warning.is_some() => self.kept.warning.clone(),
            None => Some(
                "The download list is unavailable. Changes will not be saved \
                 when you close Bear Torrent."
                    .into(),
            ),
            Some(store) => store
                .warning()
                .map(|error| {
                    format!(
                "List changes are waiting to be saved. Bear Torrent will \
                 retry. {}",
                safety::clean(&error)
            )
                })
                .or_else(|| self.kept.warning.clone()),
        }
    }

    /// Closing now would cut a download short.
    pub(super) fn unfinished(&self) -> bool {
        self.items.iter().any(|i| {
            let p = i.progress();
            !p.finished && p.phase() == Phase::Active
        })
    }

    /// Whether to go on closing. Asking to close again while the question is
    /// open is an answer too.
    pub(super) fn may_close(&mut self) -> bool {
        if self.closing == Closing::No && self.unfinished() {
            self.closing = Closing::Asking;
            return false;
        }
        true
    }
}
