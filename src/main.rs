#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod source;
mod transfer;

use eframe::egui::{self, Color32, RichText};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};
use transfer::{Action, Phase, Progress, Review, Transfer};

const MINT: Color32 = Color32::from_rgb(98, 226, 187);
const RED: Color32 = Color32::from_rgb(255, 128, 122);
const AMBER: Color32 = Color32::from_rgb(245, 196, 105);

struct Client {
    source: String,
    folder: PathBuf,
    seed: bool,
    active: Option<Transfer>,
    focus_source: bool,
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

fn default_folder() -> PathBuf {
    dirs::download_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Bear Torrent")
}

fn open_folder(folder: &Path) {
    let program = if cfg!(windows) {
        "explorer"
    } else {
        "xdg-open"
    };
    if let Ok(mut child) = std::process::Command::new(program).arg(folder).spawn() {
        std::thread::spawn(move || child.wait());
    }
}

fn primary(text: &str) -> egui::Button<'_> {
    egui::Button::new(RichText::new(text).strong().color(Color32::BLACK)).fill(MINT)
}

/// One line that shortens to fit and shows the full path on hover.
fn path_label(ui: &mut egui::Ui, path: &Path) {
    let text = path.display().to_string();
    ui.add(egui::Label::new(&text).truncate())
        .on_hover_text(text);
}

/// The review screen. Returns true when the user accepts it.
fn review_panel(ui: &mut egui::Ui, plan: &Review) -> bool {
    let count = plan.files.len();
    let noun = if count == 1 { "file" } else { "files" };
    ui.label(format!("{count} {noun}     •     {}", size(plan.total)));
    let row = ui.text_style_height(&egui::TextStyle::Body);
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 4.;
        egui::ScrollArea::vertical()
            .id_salt("files")
            .max_height(90.)
            .show_rows(ui, row, count, |ui, rows| {
                for (name, len) in &plan.files[rows] {
                    ui.add(egui::Label::new(format!("{}   {name}", size(*len))).truncate());
                }
            });
    });
    match plan.free {
        Some(free) if free < plan.needed => {
            ui.colored_label(
                AMBER,
                format!(
                    "Not enough disk space: {} needed, {} free.",
                    size(plan.needed),
                    size(free)
                ),
            );
        }
        Some(free) => {
            ui.weak(format!("{} free on this disk", size(free)));
        }
        None => {}
    }
    if plan.existing > 0 {
        ui.colored_label(
            AMBER,
            format!(
                "Already here: {} of {count} {noun}. Resuming checks existing files and \
                 overwrites any parts that do not match this torrent.",
                plan.existing
            ),
        );
    }
    let text = if plan.existing > 0 {
        "Resume download"
    } else {
        "Start download"
    };
    ui.add(primary(text)).clicked()
}

impl Client {
    fn begin(&mut self) {
        self.active = Some(transfer::start(
            self.source.clone(),
            self.folder.clone(),
            self.seed,
        ));
    }

    fn panel(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing = egui::vec2(10., 10.);
        ui.spacing_mut().button_padding = egui::vec2(14., 7.);
        ui.label(RichText::new("Bear Torrent").strong().size(26.));
        ui.separator();
        match self.active.as_ref().map(|t| t.progress.borrow().clone()) {
            Some(p) => self.transfer_panel(ui, p),
            None => self.form(ui),
        }
    }

    fn transfer_panel(&mut self, ui: &mut egui::Ui, p: Progress) {
        let Some(task) = &self.active else { return };
        let send = |action| {
            let _ = task.commands.send(action);
        };
        let (mut back, mut again) = (false, false);
        if !p.title.is_empty() {
            ui.heading(&p.title);
        }
        let color = if p.phase == Phase::Failed { RED } else { MINT };
        ui.colored_label(color, &p.status);
        match p.phase {
            Phase::Finding => {
                let waited = task.started.elapsed().as_secs();
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(format!("{waited} s"));
                });
                if waited >= 30 {
                    ui.colored_label(
                        AMBER,
                        "No peer has sent the details yet. This torrent may have no active \
                         peers. You can keep waiting or cancel.",
                    );
                }
                back = ui.button("Cancel").clicked();
            }
            Phase::Review => {
                path_label(ui, &self.folder);
                if let Some(plan) = &p.review {
                    if review_panel(ui, plan) {
                        send(Action::Begin);
                    }
                }
                back = ui.button("Back").clicked();
            }
            _ => {
                if p.total > 0 {
                    ui.add(
                        egui::ProgressBar::new(p.bytes as f32 / p.total as f32)
                            .fill(MINT.gamma_multiply(0.5))
                            .show_percentage(),
                    );
                    ui.label(format!(
                        "{} of {}     •     Uploaded {}",
                        size(p.bytes),
                        size(p.total),
                        size(p.uploaded)
                    ));
                }
                if !p.rates.is_empty() {
                    ui.label(&p.rates);
                }
                path_label(ui, &self.folder);
                ui.horizontal(|ui| {
                    if p.phase.ended() {
                        match p.phase {
                            Phase::Stopped => again = ui.add(primary("Resume")).clicked(),
                            Phase::Failed => again = ui.add(primary("Try again")).clicked(),
                            _ => {}
                        }
                        if self.folder.is_dir() && ui.button("Open folder").clicked() {
                            open_folder(&self.folder);
                        }
                        back = ui.button("Back to downloads").clicked();
                    } else {
                        let paused = p.phase == Phase::Paused;
                        let text = if paused { "Resume" } else { "Pause" };
                        if ui.add_enabled(p.ready, egui::Button::new(text)).clicked() {
                            send(if paused {
                                Action::Resume
                            } else {
                                Action::Pause
                            });
                        }
                        if ui.button("Stop and keep files").clicked() {
                            send(Action::Stop);
                        }
                    }
                });
            }
        }
        if !p.phase.ended() {
            ui.ctx().request_repaint_after(Duration::from_millis(300));
        }
        if back {
            self.active = None;
        } else if again {
            self.begin();
        }
    }

    fn form(&mut self, ui: &mut egui::Ui) {
        if let Some(path) = ui
            .ctx()
            .input(|i| i.raw.dropped_files.first().map(|f| f.path().to_path_buf()))
        {
            self.source = path.display().to_string();
        }
        let mut submit = false;
        ui.label("Magnet link or local .torrent file");
        ui.horizontal(|ui| {
            let edit = ui.add(
                egui::TextEdit::singleline(&mut self.source)
                    .hint_text("Paste a link or drop a file")
                    .margin(egui::vec2(8., 7.))
                    .desired_width((ui.available_width() - 125.).max(90.)),
            );
            if std::mem::take(&mut self.focus_source) {
                edit.request_focus();
            }
            submit = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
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
            path_label(ui, &self.folder);
        });
        ui.checkbox(&mut self.seed, "Keep seeding after completion");
        ui.weak("Peers can see your IP address. Pieces may upload while downloading.");
        let ready = !self.source.trim().is_empty();
        let clicked = ui.add_enabled(ready, primary("Review torrent")).clicked();
        if ready && (clicked || submit) {
            self.begin();
        }
    }
}

impl eframe::App for Client {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(Color32::from_rgb(21, 27, 36))
                    .inner_margin(24),
            )
            .show(ui, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| self.panel(ui));
            });
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        if let Some(folder) = self.folder.to_str() {
            storage.set_string("folder", folder.into());
        }
        storage.set_string("seed", self.seed.to_string());
    }

    fn persist_egui_memory(&self) -> bool {
        false
    }
}

fn main() -> eframe::Result {
    let runtime = tokio::runtime::Runtime::new().expect("Could not start worker threads");
    let _entered = runtime.enter();
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/bear-torrent.png"))
        .expect("The bundled icon is valid");
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_app_id("bear-torrent")
            .with_icon(icon)
            .with_inner_size([600., 460.])
            .with_min_inner_size([420., 360.]),
        persist_window: false,
        ..Default::default()
    };
    eframe::run_native(
        "Bear Torrent",
        options,
        Box::new(|cc| {
            // The colors are designed for dark, whatever the system prefers.
            cc.egui_ctx.set_theme(egui::Theme::Dark);
            let source = std::env::args_os()
                .nth(1)
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let saved = |key| cc.storage.and_then(|s| s.get_string(key));
            Ok(Box::new(Client {
                focus_source: source.is_empty(),
                source,
                // Fall back if the saved folder is gone, such as an unplugged drive.
                folder: saved("folder")
                    .map(PathBuf::from)
                    .filter(|p| p.is_dir())
                    .unwrap_or_else(default_folder),
                active: None,
                seed: saved("seed").is_some_and(|s| s == "true"),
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
        focus_source: false,
    };
    let ctx = egui::Context::default();
    let mut output = ctx.run_ui(Default::default(), |ui| {
        egui::CentralPanel::default().show(ui, |ui| client.panel(ui));
    });
    output.textures_delta.clear();
    assert!(!output.shapes.is_empty());
    assert!(client.active.is_none());
}
