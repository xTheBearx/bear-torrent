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
mod instance;
mod list;
#[cfg(target_os = "macos")]
mod macos;
mod network;
mod notify;
mod safety;
mod settings;
mod source;
mod storage;
mod system;
mod theme;
mod transfer;
mod widgets;
mod window;

use eframe::egui;
use engine::Engine;
use std::{sync::mpsc, time::Duration};
use window::{Client, Saved};

/// Names the folder for settings and the list.
const APP_ID: &str = "bear-torrent";

fn main() -> eframe::Result {
    let links: Vec<_> = std::env::args_os()
        .skip(1)
        .map(|arg| instance::absolute(&arg.to_string_lossy()))
        .collect();
    let data = eframe::storage_dir(APP_ID);
    let owner = match &data {
        Some(folder) => {
            match instance::start(folder, &links, Duration::from_secs(4)) {
                instance::Start::First(owner) => owner,
                instance::Start::Passed => return Ok(()),
                instance::Start::Stuck => {
                    rfd::MessageDialog::new()
                        .set_title("Bear Torrent")
                        .set_description(
                            "Bear Torrent is already open but does not \
                             answer. Close it, then try again.",
                        )
                        .show();
                    return Ok(());
                }
            }
        }
        None => None,
    };
    let runtime =
        tokio::runtime::Runtime::new().expect("Could not start worker threads");
    let entered = runtime.enter();
    let icon = eframe::icon_data::from_png_bytes(include_bytes!(
        "../assets/bear-torrent.png"
    ))
    .expect("The bundled icon is valid");
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_app_id(APP_ID)
            .with_icon(icon)
            .with_inner_size([860., 540.])
            .with_min_inner_size([460., 380.]),
        persist_window: true,
        ..Default::default()
    };
    let (tell, incoming) = mpsc::channel();
    #[cfg(target_os = "macos")]
    let from_macos = tell.clone();
    let create =
        move |cc: &eframe::CreationContext| -> Result<Box<dyn eframe::App>, _> {
            #[cfg(target_os = "macos")]
            macos::ready(&cc.egui_ctx);
            let saved = Saved::load(cc.storage);
            theme::install(&cc.egui_ctx);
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
        };
    #[cfg(not(target_os = "macos"))]
    let result = eframe::run_native("Bear Torrent", options, Box::new(create));
    #[cfg(target_os = "macos")]
    let result = {
        let events =
            winit::event_loop::EventLoop::<eframe::UserEvent>::with_user_event(
            )
            .build()?;
        macos::on_open(macos::handoff(from_macos))
            .map_err(|e| eframe::Error::AppCreation(e.into()))?;
        let mut app = eframe::create_native(
            "Bear Torrent",
            options,
            Box::new(create),
            &events,
        );
        events.run_app(&mut app)?;
        Ok(())
    };

    // The list writer has its own acknowledgement. An unrelated OS call in a
    // blocking worker (e.g. adapter enumeration) must not hold exit
    // indefinitely.
    drop(entered);
    runtime.shutdown_timeout(Duration::from_secs(5));
    result
}
