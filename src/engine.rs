//! One torrent engine for every transfer. It runs only while a transfer needs
//! it, and only on the network the user chose.

use crate::network::{self, Choice, Network};
use anyhow::Result;
use librqbit::{
    limits::LimitsConfig, DhtSessionConfig, ListenerOptions, Session,
    SessionOptions,
};
use std::{
    num::NonZeroU32,
    path::PathBuf,
    sync::{
        atomic::{AtomicUsize, Ordering::SeqCst},
        Arc, Mutex,
    },
    time::Duration,
};
use tokio::sync::{watch, Notify};

/// Bytes per second. None is unlimited.
#[derive(Default, Clone, Copy, PartialEq, Debug)]
pub struct Limits {
    pub down: Option<NonZeroU32>,
    pub up: Option<NonZeroU32>,
}

struct Shared {
    /// For tests: stay on this computer.
    local: bool,
    limits: Mutex<Limits>,
    choice: Mutex<(Choice, u64)>,
    refresh: Arc<Notify>,
    network: watch::Sender<Network>,
    open: tokio::sync::Mutex<Option<(Network, Arc<Session>)>>,
    users: AtomicUsize,
    files: AtomicUsize,
}

#[derive(Clone)]
pub struct Engine(Arc<Shared>);

/// Keeps the engine running.
pub struct Lease {
    engine: Engine,
    pub session: Arc<Session>,
    /// Stop using the session when this is no longer the current network.
    pub network: Network,
}

/// Files that a transfer keeps open.
pub struct OpenFiles(Engine, usize);

impl Engine {
    pub fn new(limits: Limits, choice: Choice, local: bool) -> Self {
        let engine = Self(Arc::new(Shared {
            local,
            limits: limits.into(),
            network: watch::channel(choice.pending()).0,
            choice: (choice, 0).into(),
            refresh: Arc::default(),
            open: Default::default(),
            users: 0.into(),
            files: 0.into(),
        }));
        engine.watch_network();
        engine
    }

    fn watch_network(&self) {
        // Notice when the chosen network goes away or comes back.
        let shared = Arc::downgrade(&self.0);
        let refresh = self.0.refresh.clone();
        tokio::spawn(async move {
            let mut scan_failed = false;
            loop {
                let Some(engine) = shared.upgrade().map(Engine) else {
                    return;
                };
                let (choice, version) = engine.0.choice.lock().unwrap().clone();
                if choice != Choice::Any {
                    let network = Self::scan(choice, &mut scan_failed).await;
                    engine.scanned(version, network);
                }
                drop(engine);
                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_secs(2)) => {},
                    _ = refresh.notified() => {},
                }
            }
        });
    }

    async fn scan(choice: Choice, scan_failed: &mut bool) -> Network {
        let waiting = choice.pending();
        // Run enumeration off the UI thread without holding a lock.
        let scan =
            tokio::task::spawn_blocking(move || network::find(&choice)).await;
        match scan {
            Ok(Ok(network)) => {
                *scan_failed = false;
                network
            }
            _ => {
                if !*scan_failed {
                    crate::diagnostics::record(
                        "adapter scan",
                        "could not list connections",
                    );
                }
                *scan_failed = true;
                waiting
            }
        }
    }

    pub fn set_limits(&self, limits: Limits) {
        *self.0.limits.lock().unwrap() = limits;
        let engine = self.clone();
        tokio::spawn(async move {
            if let Some((_, session)) = &*engine.0.open.lock().await {
                let limits = *engine.0.limits.lock().unwrap();
                session.ratelimits.set_download_bps(limits.down);
                session.ratelimits.set_upload_bps(limits.up);
            }
        });
    }

    /// Use only this from now on.
    pub fn choose(&self, choice: Choice) {
        let mut current = self.0.choice.lock().unwrap();
        if current.0 != choice {
            current.1 = current.1.wrapping_add(1);
            current.0 = choice;
            self.publish(current.0.pending());
            self.0.refresh.notify_one();
        }
    }

    fn scanned(&self, version: u64, network: Network) {
        // Reject old results even if the user changed away and then back.
        let current = self.0.choice.lock().unwrap();
        if current.1 == version {
            self.publish(network);
        }
    }

    fn publish(&self, now: Network) {
        let changed = self.0.network.send_if_modified(|old| {
            let changed = *old != now;
            *old = now;
            changed
        });
        if changed {
            self.close(|engine, on| *on != *engine.0.network.borrow());
        }
    }

    fn close(&self, when: fn(&Engine, &Network) -> bool) {
        let engine = self.clone();
        tokio::spawn(async move {
            let mut open = engine.0.open.lock().await;
            if open.as_ref().is_some_and(|(on, _)| when(&engine, on)) {
                if let Some((_, session)) = open.take() {
                    session.stop().await;
                }
            }
        });
    }

    pub fn network(&self) -> watch::Receiver<Network> {
        self.0.network.subscribe()
    }

    /// Start the engine if needed. Waits while the chosen network is missing.
    pub async fn lease(&self) -> Result<Lease> {
        let mut current = self.network();
        let mut tries = 0;
        loop {
            let network = current.borrow_and_update().clone();
            if matches!(network, Network::Missing(_)) {
                current.changed().await?;
                continue;
            }

            match self.try_lease(network.clone(), &current).await {
                Ok(Some(lease)) => return Ok(lease),
                Ok(None) => continue,
                Err(e) => {
                    // An adapter that comes or goes can need a moment.
                    tries += 1;
                    if network == Network::Any || tries > 15 {
                        return Err(e);
                    }
                    tokio::time::sleep(Duration::from_secs(2)).await;
                }
            }
        }
    }

    async fn ready_to_open(
        open: &mut Option<(Network, Arc<Session>)>,
        network: &Network,
        current: &watch::Receiver<Network>,
    ) -> bool {
        if *current.borrow() != *network {
            return false;
        }
        if let Some((_, old)) = open.take_if(|(on, _)| on != network) {
            old.stop().await;
        }
        *current.borrow() == *network
    }

    /// None means the preferred adapter changed while we held the session lock.
    async fn try_lease(
        &self,
        network: Network,
        current: &watch::Receiver<Network>,
    ) -> Result<Option<Lease>> {
        let mut open = self.0.open.lock().await;
        if !Self::ready_to_open(&mut open, &network, current).await {
            return Ok(None);
        }
        let session = match &*open {
            Some((_, session)) => session.clone(),
            None => match self.start_session(&network).await {
                Ok(session) => session,
                Err(_) if *current.borrow() != network => return Ok(None),
                Err(e) => return Err(e),
            },
        };
        // The preference may have changed while opening a session.
        if *current.borrow() != network {
            session.stop().await;
            *open = None;
            return Ok(None);
        }
        *open = Some((network.clone(), session.clone()));
        Ok(Some(self.track_session(network, session)))
    }

    fn track_session(&self, network: Network, session: Arc<Session>) -> Lease {
        self.0.users.fetch_add(1, SeqCst);
        Lease {
            engine: self.clone(),
            session,
            network,
        }
    }

    async fn start_session(&self, network: &Network) -> Result<Arc<Session>> {
        let limits = *self.0.limits.lock().unwrap();
        open_session(network, limits, self.0.local).await
    }

    /// How many more files the system lets the app open.
    #[cfg(unix)]
    pub fn most_files(&self) -> Option<usize> {
        Some(
            crate::safety::most_open_files()
                .saturating_sub(self.0.files.load(SeqCst)),
        )
    }

    #[cfg(not(unix))]
    pub fn most_files(&self) -> Option<usize> {
        None
    }

    pub fn open_files(&self, count: usize) -> OpenFiles {
        self.0.files.fetch_add(count, SeqCst);
        OpenFiles(self.clone(), count)
    }
}

impl Drop for OpenFiles {
    fn drop(&mut self) {
        self.0 .0.files.fetch_sub(self.1, SeqCst);
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        if self.engine.0.users.fetch_sub(1, SeqCst) == 1 {
            self.engine
                .close(|engine, _| engine.0.users.load(SeqCst) == 0);
        }
    }
}

fn session_options(
    network: &Network,
    limits: Limits,
    local: bool,
    ipv4_only: bool,
) -> SessionOptions {
    let bind_device_name = match network {
        Network::Only(adapter) => Some(adapter.name.clone()),
        _ => None,
    };
    SessionOptions {
        dht: (!local).then(|| DhtSessionConfig {
            persistence: None,
            ..Default::default()
        }),
        listen: Some(ListenerOptions {
            ipv4_only,
            ..Default::default()
        }),
        bind_device_name,
        disable_local_service_discovery: true,
        ratelimits: LimitsConfig {
            upload_bps: limits.up,
            download_bps: limits.down,
        },
        ipv4_only,
        ..Default::default()
    }
}

pub async fn open_session(
    network: &Network,
    limits: Limits,
    local: bool,
) -> Result<Arc<Session>> {
    let options =
        |ipv4_only| session_options(network, limits, local, ipv4_only);
    // Transfers bring their own folder.
    let folder = PathBuf::new();
    let one_adapter_on_windows =
        cfg!(windows) && matches!(network, Network::Only(_));
    if !one_adapter_on_windows {
        if let Ok(session) =
            Session::new_with_opts(folder.clone(), options(false)).await
        {
            return Ok(session);
        }
        // Some systems have IPv6 turned off.
    }
    Session::new_with_opts(folder, options(true)).await
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_starts_until_the_chosen_network_is_there() {
    let missing = Choice::Adapter("no such".into());
    let engine = Engine::new(Limits::default(), missing, true);
    let short = Duration::from_millis(500);
    assert!(tokio::time::timeout(short, engine.lease()).await.is_err());
    assert!(engine.0.open.lock().await.is_none());
    engine.choose(Choice::Any);
    assert_eq!(engine.lease().await.unwrap().network, Network::Any);
}

#[tokio::test]
async fn an_old_scan_cannot_restore_an_unrestricted_connection() {
    let engine = Engine::new(Limits::default(), Choice::Any, true);
    let choice = Choice::Adapter("no such adapter".into());
    engine.choose(choice.clone());
    assert_eq!(*engine.network().borrow(), choice.pending());
    engine.scanned(0, Network::Any);
    assert_eq!(*engine.network().borrow(), choice.pending());
    engine.choose(Choice::Any);
    engine.scanned(1, choice.pending());
    assert_eq!(*engine.network().borrow(), Network::Any);
    engine.choose(choice.clone());
    engine.scanned(1, Network::Any);
    assert_eq!(*engine.network().borrow(), choice.pending());
}

#[tokio::test]
async fn stale_adapter_request_does_not_claim_a_session() {
    let missing = Choice::Adapter("absent adapter".into());
    let engine = Engine::new(Limits::default(), missing, true);
    let network = engine.network();
    assert!(engine
        .try_lease(Network::Any, &network)
        .await
        .unwrap()
        .is_none());
    assert_eq!(engine.0.users.load(SeqCst), 0);
    assert!(engine.0.open.lock().await.is_none());
}

#[tokio::test]
async fn simultaneous_users_keep_the_session_until_the_last_lease() {
    let engine = Engine::new(Limits::default(), Choice::Any, true);
    let (first, second) =
        tokio::try_join!(engine.lease(), engine.lease()).unwrap();
    assert!(Arc::ptr_eq(&first.session, &second.session));
    drop(first);
    tokio::task::yield_now().await;
    let next = engine.lease().await.unwrap();
    assert!(Arc::ptr_eq(&second.session, &next.session));
    drop((second, next));
    assert_eq!(engine.0.users.load(SeqCst), 0);
}
