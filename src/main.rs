//! Initialize the desktop runtime and route launch requests.

#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod background;
mod controls;
#[cfg(target_os = "linux")]
mod dbus;
mod default_app;
mod diagnostics;
mod downloads;
mod engine;
mod help;
mod instance;
mod list;
#[cfg(target_os = "macos")]
mod macos;
mod motion;
mod network;
mod notify;
mod safety;
mod settings;
mod source;
mod storage;
mod system;
mod theme;
mod transfer;
mod update;
mod widgets;
mod window;

use eframe::egui;
use engine::Engine;
use std::{sync::mpsc, time::Duration};
use window::{Client, Saved};

/// Names the folder for settings and the list.
const APP_ID: &str = "bear-torrent";

struct Startup {
    data: Option<std::path::PathBuf>,
    owner: Option<instance::Owner>,
    links: Vec<String>,
}

fn main() -> eframe::Result {
    diagnostics::watch_for_panics();
    let Some(startup) = Startup::claim() else {
        return Ok(());
    };
    let runtime =
        tokio::runtime::Runtime::new().expect("Could not start worker threads");
    let entered = runtime.enter();
    let result = startup.run();
    // The list writer has its own acknowledgement. An unrelated OS call in a
    // blocking worker (e.g. adapter enumeration) must not hold exit
    // indefinitely.
    drop(entered);
    runtime.shutdown_timeout(Duration::from_secs(5));
    update::start_successor();
    result
}

fn options() -> eframe::NativeOptions {
    let icon = eframe::icon_data::from_png_bytes(include_bytes!(
        "../packaging/bear-torrent.png"
    ))
    .expect("The bundled icon is valid");
    eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_app_id(APP_ID)
            .with_icon(icon)
            .with_inner_size([860., 540.])
            .with_min_inner_size([460., 380.]),
        persist_window: true,
        ..Default::default()
    }
}

impl Startup {
    fn claim() -> Option<Self> {
        let links: Vec<_> = std::env::args_os()
            .skip(1)
            .map(|arg| instance::absolute(&arg.to_string_lossy()))
            .collect();
        let data = eframe::storage_dir(APP_ID);
        let owner = match &data {
            Some(folder) => {
                match instance::start(folder, &links, Duration::from_secs(4)) {
                    instance::Start::First(owner) => owner,
                    instance::Start::Passed => return None,
                    instance::Start::Stuck => {
                        rfd::MessageDialog::new()
                            .set_title("Bear Torrent")
                            .set_description(
                                "Bear Torrent is already open but does not \
                                 answer. Close it, then try again.",
                            )
                            .show();
                        return None;
                    }
                }
            }
            None => None,
        };
        Some(Self { data, owner, links })
    }

    fn create(
        self,
        tell: mpsc::Sender<Vec<String>>,
        incoming: mpsc::Receiver<Vec<String>>,
    ) -> eframe::AppCreator<'static> {
        let Self { owner, data, links } = self;
        Box::new(move |cc| {
            #[cfg(target_os = "macos")]
            macos::ready(&cc.egui_ctx);
            let saved = Saved::load(cc.storage);
            theme::install(&cc.egui_ctx);
            motion::look();
            // Without the lock another window may be using the list.
            let data = data.filter(|_| owner.is_some());
            let engine = Engine::new(saved.limits, saved.choice.clone(), false);
            let mut client = Client::new(engine, None, links, incoming);
            client.restore(saved, &cc.egui_ctx);
            client.begin_loading(data, &cc.egui_ctx);
            if let Some(owner) = owner {
                let ctx = cc.egui_ctx.clone();
                owner.watch(move |links| {
                    let sent = tell.send(links).is_ok();
                    ctx.request_repaint();
                    sent
                });
            }
            Ok(Box::new(client))
        })
    }

    fn run(self) -> eframe::Result {
        let options = options();
        let (tell, incoming) = mpsc::channel();
        #[cfg(target_os = "macos")]
        let from_macos = tell.clone();
        let create = self.create(tell, incoming);
        #[cfg(not(target_os = "macos"))]
        {
            eframe::run_native("Bear Torrent", options, create)
        }
        #[cfg(target_os = "macos")]
        {
            use winit::event_loop::EventLoop;
            let events =
                EventLoop::<eframe::UserEvent>::with_user_event().build()?;
            macos::on_open(macos::handoff(from_macos))
                .map_err(|e| eframe::Error::AppCreation(e.into()))?;
            let mut app =
                eframe::create_native("Bear Torrent", options, create, &events);
            events.run_app(&mut app)?;
            Ok(())
        }
    }
}
