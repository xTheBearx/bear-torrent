#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod source;
mod transfer;

use eframe::egui::{self, Color32, RichText};
use std::{path::PathBuf, time::Duration};
use transfer::{Action, Transfer};

const MINT: Color32 = Color32::from_rgb(98, 226, 187);

struct Client {
    source: String,
    folder: PathBuf,
    seed: bool,
    recheck: bool,
    active: Option<Transfer>,
}

fn size(bytes: u64) -> String {
    let mut n = bytes as f64;
    for unit in ["B", "KiB", "MiB", "GiB", "TiB"] {
        if n < 1024. || unit == "TiB" {
            return format!("{n:.1} {unit}");
        }
        n /= 1024.;
    }
    unreachable!()
}

impl Client {
    fn panel(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing = egui::vec2(10., 12.);
        ui.spacing_mut().button_padding = egui::vec2(14., 7.);
        ui.label(RichText::new("Bear Torrent").strong().size(26.));
        ui.separator();
        if let Some(task) = &self.active {
            let p = task.progress.borrow().clone();
            if !p.title.is_empty() {
                ui.heading(&p.title);
            }
            ui.colored_label(MINT, &p.status);
            ui.add(
                egui::ProgressBar::new(p.bytes as f32 / p.total.max(1) as f32)
                    .fill(MINT)
                    .show_percentage(),
            );
            ui.label(format!(
                "{} of {}     •     Uploaded {}",
                size(p.bytes),
                size(p.total),
                size(p.uploaded)
            ));
            ui.label(p.rates);
            ui.weak(self.folder.display().to_string());
            if p.done {
                if ui.button("Back to downloads").clicked() {
                    self.active = None;
                }
            } else {
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            p.ready,
                            egui::Button::new(if p.paused { "Resume" } else { "Pause" }),
                        )
                        .clicked()
                    {
                        let _ = task.commands.send(if p.paused {
                            Action::Resume
                        } else {
                            Action::Pause
                        });
                    }
                    if ui.button("Stop and keep files").clicked() {
                        let _ = task.commands.send(Action::Stop);
                    }
                });
                ui.ctx().request_repaint_after(Duration::from_millis(300));
            }
            return;
        }
        if let Some(path) = ui
            .ctx()
            .input(|i| i.raw.dropped_files.first().and_then(|f| f.path.clone()))
        {
            self.source = path.display().to_string();
        }
        ui.label("Magnet link or local .torrent file");
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.source)
                    .hint_text("Paste a link or drop a file")
                    .desired_width((ui.available_width() - 110.).max(90.)),
            );
            if ui.button("Browse…").clicked() {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("Torrent", &["torrent"])
                    .pick_file()
                {
                    self.source = path.display().to_string();
                }
            }
        });
        ui.label("Save to");
        ui.horizontal(|ui| {
            if ui.button("Change…").clicked() {
                if let Some(path) = rfd::FileDialog::new().pick_folder() {
                    self.folder = path;
                }
            }
            ui.label(self.folder.display().to_string());
        });
        ui.checkbox(&mut self.seed, "Keep seeding after completion");
        ui.checkbox(
            &mut self.recheck,
            "Resume from disk (can overwrite matching files)",
        );
        ui.weak("Peers can see your IP address. Pieces may upload while downloading.");
        let start = egui::Button::new(
            RichText::new("Start download")
                .strong()
                .color(Color32::BLACK),
        )
        .fill(MINT);
        if ui
            .add_enabled(!self.source.trim().is_empty(), start)
            .clicked()
        {
            self.active = Some(transfer::start(
                self.source.clone(),
                self.folder.clone(),
                self.seed,
                self.recheck,
            ));
            self.recheck = false;
        }
    }
}

impl eframe::App for Client {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(Color32::from_rgb(21, 27, 36))
                    .inner_margin(24),
            )
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| self.panel(ui));
            });
    }
}

fn main() -> eframe::Result {
    let runtime = tokio::runtime::Runtime::new().expect("Could not start worker threads");
    let _entered = runtime.enter();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([600., 440.])
            .with_min_inner_size([400., 320.]),
        ..Default::default()
    };
    eframe::run_native(
        "Bear Torrent",
        options,
        Box::new(|cc| {
            cc.egui_ctx.set_visuals(egui::Visuals::dark());
            Ok(Box::new(Client {
                source: std::env::args_os()
                    .nth(1)
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
                folder: dirs::download_dir()
                    .or_else(dirs::home_dir)
                    .unwrap_or_else(|| PathBuf::from("."))
                    .join("Bear Torrent"),
                active: None,
                seed: false,
                recheck: false,
            }))
        }),
    )
}

#[test]
fn opening_a_link_requires_confirmation() {
    let mut client = Client {
        source: "magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567".into(),
        folder: "Downloads".into(),
        active: None,
        seed: false,
        recheck: false,
    };
    let ctx = egui::Context::default();
    let output = ctx.run(Default::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| client.panel(ui));
    });
    assert!(!output.shapes.is_empty());
    assert!(client.active.is_none());
}
