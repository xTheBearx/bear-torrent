#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod safety;
mod source;
mod theme;
mod transfer;

use eframe::egui::{self, RichText};
use safety::Risk;
use std::{
    path::{Path, PathBuf},
    time::Duration,
};
use theme::{banner, bar, bold, card, colors, heading, pill, primary, progress, step, Tone};
use transfer::{Action, Phase, Progress, Review, Transfer};

struct Client {
    source: String,
    folder: PathBuf,
    seed: bool,
    active: Option<Transfer>,
    focus_source: bool,
    /// The user agreed to replace files that are already there.
    overwrite: bool,
    theme: egui::ThemePreference,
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

fn count(n: usize, noun: &str) -> String {
    format!("{n} {noun}{}", if n == 1 { "" } else { "s" })
}

/// One line that shortens to fit and shows the full path on hover.
fn path_label(ui: &mut egui::Ui, path: &Path) {
    let text = path.display().to_string();
    let shown = RichText::new(&text).monospace().color(colors(ui).file);
    ui.add(egui::Label::new(shown).truncate())
        .on_hover_text(text);
}

/// Shorten in the middle, so that the ending that says what a file is stays in view.
fn shorten(text: &str, max: usize) -> String {
    let len = text.chars().count();
    if len <= max {
        return text.into();
    }
    let end = (max / 2).min(24);
    let start: String = text.chars().take(max.saturating_sub(end + 1)).collect();
    let rest: String = text.chars().skip(len - end).collect();
    format!("{start}…{rest}")
}

fn file_table(ui: &mut egui::Ui, plan: &Review) {
    let p = colors(ui);
    egui::Frame::new()
        .fill(p.panel)
        .stroke(egui::Stroke::new(1., p.border))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.;
            let width = ui.available_width();
            let mono = egui::TextStyle::Monospace.resolve(ui.style());
            let letter = ui
                .painter()
                .layout_no_wrap("0".into(), mono, p.text)
                .size()
                .x;
            let fits = ((width - 234.) / letter).max(20.) as usize;
            let row = |ui: &mut egui::Ui, height, cells: [RichText; 3], full: &str| {
                let (rect, _) =
                    ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
                let inner = rect.shrink2(egui::vec2(8., 0.));
                let (size, note) = (inner.right() - 210., inner.right() - 126.);
                let ends = [size - 8., note - 8., inner.right()];
                let starts = [inner.left(), size, note];
                for ((cell, x0), x1) in cells.into_iter().zip(starts).zip(ends) {
                    let area = egui::Rect::from_x_y_ranges(x0..=x1, rect.y_range());
                    let layout = egui::Layout::left_to_right(egui::Align::Center);
                    let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(area).layout(layout));
                    let label = ui.add(egui::Label::new(cell).truncate());
                    if x0 == starts[0] && !full.is_empty() {
                        label.on_hover_text(full);
                    }
                }
                rect
            };
            let head = |t: &str| {
                RichText::new(t)
                    .size(11.)
                    .extra_letter_spacing(1.)
                    .color(p.muted)
            };
            let top = row(ui, 24., [head("File"), head("Size"), head("Note")], "");
            ui.painter()
                .hline(top.x_range(), top.bottom(), egui::Stroke::new(1., p.border));
            egui::ScrollArea::vertical()
                .id_salt("files")
                .auto_shrink([false, true])
                .max_height((ui.available_height() - 2.).max(66.))
                .show_rows(ui, 22., plan.files.len(), |ui, rows| {
                    for file in &plan.files[rows] {
                        let (note, color) = match (file.risk, file.exists) {
                            (Some(Risk::Disguised), _) => ("Disguised program", p.fail),
                            (Some(Risk::Program), _) => ("Program", p.warn),
                            (None, true) => ("Already here", p.muted),
                            (None, false) => ("", p.muted),
                        };
                        let cells = [
                            RichText::new(shorten(&file.name, fits))
                                .monospace()
                                .color(p.file),
                            RichText::new(size(file.len)),
                            RichText::new(note).color(color),
                        ];
                        row(ui, 22., cells, &file.name);
                    }
                });
        });
}

fn review_panel(ui: &mut egui::Ui, plan: &Review, folder: &Path, overwrite: &mut bool) {
    let mut facts = format!("{} · {}", count(plan.files.len(), "file"), size(plan.total));
    if let Some(free) = plan.free {
        facts += &format!(" · {} free on this disk", size(free));
    }
    ui.weak(facts);
    ui.horizontal(|ui| {
        ui.label("Save to");
        path_label(ui, folder);
    });
    let risky = |risk| plan.files.iter().filter(|f| f.risk == Some(risk)).count();
    match (risky(Risk::Disguised), risky(Risk::Program)) {
        (0, 0) => {}
        (0, n) => banner(
            ui,
            Tone::Warning,
            &format!(
                "{} can run code when opened. Open programs only if you trust the source.",
                count(n, "file")
            ),
            |_| {},
        ),
        (n, _) => banner(
            ui,
            Tone::Danger,
            &format!(
                "{} pretending to be another kind of file. This is a common way to spread \
                 malware.",
                if n == 1 {
                    "1 program is".into()
                } else {
                    format!("{n} programs are")
                }
            ),
            |_| {},
        ),
    }
    if let Some(free) = plan.free.filter(|free| *free < plan.needed) {
        let text = format!(
            "Not enough disk space: {} needed, {} free.",
            size(plan.needed),
            size(free)
        );
        banner(ui, Tone::Warning, &text, |_| {});
    }
    if plan.existing > 0 {
        let text = format!(
            "{} already in this folder. Parts that do not match this torrent will be replaced.",
            count(plan.existing, "file")
        );
        banner(ui, Tone::Warning, &text, |ui| {
            ui.checkbox(
                overwrite,
                "These are from an earlier download of this torrent",
            );
        });
    }
    file_table(ui, plan);
}

/// Buttons for the current step, and what they mean.
#[derive(Default)]
struct Buttons {
    back: bool,
    again: bool,
}

impl Client {
    fn begin(&mut self) {
        self.active = Some(transfer::start(
            self.source.clone(),
            self.folder.clone(),
            self.seed,
        ));
    }

    fn window(&mut self, ui: &mut egui::Ui) {
        let p = colors(ui);
        let progress = self.active.as_ref().map(|t| t.progress.borrow().clone());
        let current = match progress.as_ref().map(|p| p.phase) {
            None => 0,
            Some(Phase::Finding | Phase::Review) => 1,
            // Refused before there was anything to download.
            Some(Phase::Failed) if progress.as_ref().is_some_and(|p| p.total == 0) => 1,
            Some(_) => 2,
        };
        egui::Panel::top("steps")
            .exact_size(40.)
            .frame(bar(ui).inner_margin(egui::Margin {
                right: 12,
                ..egui::Margin::ZERO
            }))
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.;
                    for (i, name) in ["Add", "Review", "Download"].into_iter().enumerate() {
                        step(ui, name, i == current);
                    }
                    let right = egui::Layout::right_to_left(egui::Align::Center);
                    ui.with_layout(right, |ui| self.theme_menu(ui));
                });
            });
        egui::Panel::bottom("status")
            .exact_size(32.)
            .frame(bar(ui))
            .show(ui, |ui| {
                let right = egui::Layout::right_to_left(egui::Align::Center);
                ui.with_layout(right, |ui| {
                    match progress.as_ref().map(|p| p.phase) {
                        Some(Phase::Complete) => pill(ui, "✓ complete", p.pass),
                        Some(Phase::Failed) => pill(ui, "✗ failed", p.fail),
                        _ => {}
                    }
                    let rates = progress.as_ref().map(|p| &*p.rates).unwrap_or_default();
                    let text = if rates.is_empty() {
                        "Peers can see your IP address. Pieces may upload while downloading."
                    } else {
                        rates
                    };
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.add(egui::Label::new(RichText::new(text).size(12.)).truncate());
                    });
                });
            });
        let mut buttons = Buttons::default();
        let mut submit = false;
        egui::Panel::bottom("actions")
            .exact_size(46.)
            .show_separator_line(false)
            .frame(
                egui::Frame::new()
                    .fill(p.window)
                    .inner_margin(egui::Margin::symmetric(12, 0)),
            )
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| match &progress {
                    Some(p) => buttons = self.transfer_buttons(ui, p),
                    None => {
                        let ready = !self.source.trim().is_empty();
                        let button = primary(ui, "Review torrent");
                        submit = ui.add_enabled(ready, button).clicked();
                    }
                });
            });
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(p.window).inner_margin(12))
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink(false)
                    .show(ui, |ui| match &progress {
                        Some(p) => self.transfer_panel(ui, p),
                        None => submit |= self.form(ui),
                    });
            });
        if let Some(p) = &progress {
            if !p.phase.ended() {
                ui.ctx().request_repaint_after(Duration::from_millis(300));
            }
            if p.status.starts_with(safety::BLOCKED) {
                self.overwrite = false;
            }
        }
        if buttons.back {
            self.active = None;
        } else if buttons.again {
            self.begin();
        } else if submit && !self.source.trim().is_empty() {
            self.overwrite = false;
            self.begin();
        }
    }

    fn theme_menu(&mut self, ui: &mut egui::Ui) {
        use egui::ThemePreference::{Dark, Light, System};
        ui.menu_button("Theme ▼", |ui| {
            for (choice, name) in [(System, "Same as system"), (Light, "Light"), (Dark, "Dark")] {
                if ui.radio_value(&mut self.theme, choice, name).clicked() {
                    ui.ctx().set_theme(choice);
                    ui.close();
                }
            }
        });
    }

    fn transfer_buttons(&mut self, ui: &mut egui::Ui, p: &Progress) -> Buttons {
        let mut out = Buttons::default();
        let Some(task) = &self.active else { return out };
        let send = |action| {
            let _ = task.commands.send(action);
        };
        match p.phase {
            Phase::Finding => out.back = ui.button("Cancel").clicked(),
            Phase::Review => {
                let existing = p.review.as_ref().is_some_and(|r| r.existing > 0);
                let text = if existing {
                    "Resume download"
                } else {
                    "Start download"
                };
                let button = primary(ui, text);
                if ui
                    .add_enabled(!existing || self.overwrite, button)
                    .clicked()
                {
                    send(Action::Begin);
                    // Files from here on are this torrent's own.
                    self.overwrite = true;
                }
                out.back = ui.button("Back").clicked();
            }
            Phase::Active | Phase::Paused => {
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
            Phase::Complete | Phase::Stopped | Phase::Failed => {
                match p.phase {
                    Phase::Stopped => out.again = ui.add(primary(ui, "Resume")).clicked(),
                    Phase::Failed => out.again = ui.add(primary(ui, "Try again")).clicked(),
                    _ => {}
                }
                if self.folder.is_dir() && ui.button("Open folder").clicked() {
                    open_folder(&self.folder);
                }
                out.back = ui.button("Back to downloads").clicked();
            }
        }
        out
    }

    fn transfer_panel(&mut self, ui: &mut egui::Ui, p: &Progress) {
        let Some(task) = &self.active else { return };
        if !p.title.is_empty() {
            ui.add(egui::Label::new(RichText::new(&p.title).heading()).truncate())
                .on_hover_text(&p.title);
        }
        if p.phase == Phase::Failed {
            banner(ui, Tone::Danger, &p.status, |_| {});
        }
        match p.phase {
            Phase::Finding => {
                let waited = task.started.elapsed().as_secs();
                card(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(&p.status);
                        ui.weak(format!("{waited} s"));
                    });
                });
                if waited >= 30 {
                    banner(
                        ui,
                        Tone::Warning,
                        "No peer has sent the details yet. This torrent may have no active \
                         peers. You can keep waiting or cancel.",
                        |_| {},
                    );
                }
            }
            Phase::Review => {
                if let Some(plan) = &p.review {
                    review_panel(ui, plan, &self.folder, &mut self.overwrite);
                }
            }
            Phase::Failed if p.total == 0 => {}
            _ => card(ui, |ui| {
                let c = colors(ui);
                let color = match p.phase {
                    Phase::Failed => c.fail,
                    Phase::Complete => c.pass,
                    Phase::Paused | Phase::Stopped => c.muted,
                    _ => c.accent,
                };
                let part = p.bytes as f32 / p.total.max(1) as f32;
                if p.phase != Phase::Failed {
                    ui.horizontal(|ui| {
                        ui.label(bold(&p.status, 13.).color(color));
                        if p.total > 0 {
                            // Never show 100% early.
                            ui.weak(format!("{:.0}%", (part * 100.).floor()));
                        }
                    });
                }
                if p.total > 0 {
                    progress(ui, part, color);
                }
                egui::Grid::new("facts")
                    .num_columns(2)
                    .spacing([16., 4.])
                    .show(ui, |ui| {
                        if p.total > 0 {
                            ui.weak("Downloaded");
                            ui.label(format!("{} of {}", size(p.bytes), size(p.total)));
                            ui.end_row();
                            ui.weak("Uploaded");
                            ui.label(size(p.uploaded));
                            ui.end_row();
                        }
                        ui.weak("Saved to");
                        path_label(ui, &self.folder);
                        ui.end_row();
                    });
            }),
        }
    }

    /// The first step. Returns true when Enter submits it.
    fn form(&mut self, ui: &mut egui::Ui) -> bool {
        if let Some(path) = ui
            .ctx()
            .input(|i| i.raw.dropped_files.first().map(|f| f.path().to_path_buf()))
        {
            self.source = path.display().to_string();
        }
        let mut submit = false;
        // The button goes first from the right so that the field fills the rest.
        let row = |ui: &mut egui::Ui, text: &str, add: &mut dyn FnMut(&mut egui::Ui)| {
            let size = egui::vec2(ui.available_width(), 28.);
            let right = egui::Layout::right_to_left(egui::Align::Center);
            ui.allocate_ui_with_layout(size, right, |ui| {
                let button = egui::Button::new(text).min_size(egui::vec2(82., 26.));
                let clicked = ui.add(button).clicked();
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), add);
                clicked
            })
            .inner
        };
        heading(ui, "Torrent");
        card(ui, |ui| {
            let browse = row(ui, "Browse…", &mut |ui| {
                let edit = ui.add(
                    egui::TextEdit::singleline(&mut self.source)
                        .font(egui::TextStyle::Monospace)
                        .hint_text("Magnet link or .torrent file")
                        .margin(egui::vec2(6., 5.))
                        .desired_width(f32::INFINITY),
                );
                if std::mem::take(&mut self.focus_source) {
                    edit.request_focus();
                }
                submit = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            });
            if browse {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("Torrent", &["torrent"])
                    .pick_file()
                {
                    self.source = path.display().to_string();
                }
            }
            ui.weak("Paste a link, or drop a .torrent file onto this window.");
        });
        ui.add_space(4.);
        heading(ui, "Save to");
        card(ui, |ui| {
            if row(ui, "Change…", &mut |ui| path_label(ui, &self.folder)) {
                if let Some(path) = rfd::FileDialog::new().pick_folder() {
                    self.folder = path;
                }
            }
            ui.checkbox(&mut self.seed, "Keep seeding after completion");
        });
        submit
    }
}

impl eframe::App for Client {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        self.window(ui);
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        if let Some(folder) = self.folder.to_str() {
            storage.set_string("folder", folder.into());
        }
        storage.set_string("seed", self.seed.to_string());
        let theme = match self.theme {
            egui::ThemePreference::System => "system",
            egui::ThemePreference::Light => "light",
            egui::ThemePreference::Dark => "dark",
        };
        storage.set_string("theme", theme.into());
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
            .with_inner_size([640., 480.])
            .with_min_inner_size([460., 380.]),
        persist_window: false,
        ..Default::default()
    };
    eframe::run_native(
        "Bear Torrent",
        options,
        Box::new(|cc| {
            let source = std::env::args_os()
                .nth(1)
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let saved = |key| cc.storage.and_then(|s| s.get_string(key));
            let theme = match saved("theme").as_deref() {
                Some("light") => egui::ThemePreference::Light,
                Some("system") => egui::ThemePreference::System,
                _ => egui::ThemePreference::Dark,
            };
            theme::install(&cc.egui_ctx);
            cc.egui_ctx.set_theme(theme);
            Ok(Box::new(Client {
                focus_source: source.is_empty(),
                source,
                // Fall back if the saved folder is gone, such as an unplugged drive.
                folder: saved("folder")
                    .map(PathBuf::from)
                    .filter(|p| p.is_dir())
                    .unwrap_or_else(default_folder),
                active: None,
                overwrite: false,
                theme,
                seed: saved("seed").is_some_and(|s| s == "true"),
            }))
        }),
    )
}

#[test]
fn shortened_names_keep_their_ending() {
    assert_eq!(shorten("short.txt", 20), "short.txt");
    let short = shorten(&format!("{}.jpg.exe", "é".repeat(300)), 40);
    assert_eq!(short.chars().count(), 40);
    assert!(short.ends_with(".jpg.exe"));
}

#[test]
fn opening_a_link_requires_confirmation() {
    let mut client = Client {
        source: "magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567".into(),
        folder: "Downloads".into(),
        active: None,
        seed: false,
        focus_source: false,
        overwrite: false,
        theme: Default::default(),
    };
    let ctx = egui::Context::default();
    theme::install(&ctx);
    let mut output = ctx.run_ui(Default::default(), |ui| client.window(ui));
    output.textures_delta.clear();
    assert!(!output.shapes.is_empty());
    assert!(client.active.is_none());
}
