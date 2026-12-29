//! Pieces of the window that show or change one thing.

use crate::{
    engine::Limits,
    safety::Risk,
    theme::{banner, colors, Tone},
    transfer::Review,
};
use eframe::egui::{self, RichText};
use std::{collections::HashSet, num::NonZeroU32, path::Path};

const MIB: u32 = 1024 * 1024;
/// The speed limits offered, in bytes per second. The engine sends blocks of 16 KiB,
/// so it needs at least that.
const SPEEDS: [u32; 8] = [
    100 * 1024,
    250 * 1024,
    500 * 1024,
    MIB,
    2 * MIB,
    5 * MIB,
    10 * MIB,
    20 * MIB,
];

pub fn size(bytes: u64) -> String {
    let mut n = bytes as f64;
    for unit in ["B", "KiB", "MiB", "GiB", "TiB"] {
        if n < 1024. || unit == "TiB" {
            return format!("{n:.1} {unit}");
        }
        n /= 1024.;
    }
    unreachable!()
}

pub fn open_folder(folder: &Path) {
    let program = if cfg!(windows) {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    if let Ok(mut child) = std::process::Command::new(program).arg(folder).spawn() {
        std::thread::spawn(move || child.wait());
    }
}

pub fn count(n: usize, noun: &str) -> String {
    format!("{n} {noun}{}", if n == 1 { "" } else { "s" })
}

fn speed(limit: Option<NonZeroU32>) -> String {
    match limit.map(NonZeroU32::get) {
        None => "No limit".into(),
        Some(n) if n < MIB => format!("{} KiB/s", n / 1024),
        Some(n) => format!("{} MiB/s", n / MIB),
    }
}

/// A saved limit, if it is one of those offered.
pub fn saved_speed(text: Option<String>) -> Option<NonZeroU32> {
    let n = text?.parse().ok()?;
    SPEEDS.contains(&n).then(|| NonZeroU32::new(n))?
}

/// Returns true when a limit changes.
pub fn limits_row(ui: &mut egui::Ui, limits: &mut Limits) -> bool {
    let before = *limits;
    ui.horizontal(|ui| {
        for (name, limit) in [("Download", &mut limits.down), ("Upload", &mut limits.up)] {
            let label = ui.label(name);
            egui::ComboBox::from_id_salt(name)
                .selected_text(speed(*limit))
                .width(104.)
                .height(320.)
                .show_ui(ui, |ui| {
                    let offered = SPEEDS.into_iter().map(NonZeroU32::new);
                    for choice in std::iter::once(None).chain(offered) {
                        ui.selectable_value(limit, choice, speed(choice));
                    }
                })
                .response
                .labelled_by(label.id);
            ui.add_space(12.);
        }
    });
    *limits != before
}

/// One line that shortens to fit and shows the full path on hover.
pub fn path_label(ui: &mut egui::Ui, path: &Path) {
    let text = path.display().to_string();
    let shown = RichText::new(&text).monospace().color(colors(ui).file);
    ui.add(egui::Label::new(shown).truncate())
        .on_hover_text(text);
}

/// Shorten in the middle, so that the ending that says what a file is stays in view.
pub fn shorten(text: &str, max: usize) -> String {
    let len = text.chars().count();
    if len <= max {
        return text.into();
    }
    let end = (max / 2).min(24);
    let start: String = text.chars().take(max.saturating_sub(end + 1)).collect();
    let rest: String = text.chars().skip(len - end).collect();
    format!("{start}…{rest}")
}

fn file_table(ui: &mut egui::Ui, plan: &Review, skipped: &mut HashSet<usize>) {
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
            let fits = ((width - 258.) / letter).max(20.) as usize;
            let row = |ui: &mut egui::Ui, height, cells: [RichText; 3], full: &str| {
                let (rect, _) =
                    ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
                let inner = rect.shrink2(egui::vec2(8., 0.));
                let (size, note) = (inner.right() - 210., inner.right() - 126.);
                let ends = [size - 8., note - 8., inner.right()];
                let starts = [inner.left() + 24., size, note];
                for ((cell, x0), x1) in cells.into_iter().zip(starts).zip(ends) {
                    let area = egui::Rect::from_x_y_ranges(x0..=x1, rect.y_range());
                    let layout = egui::Layout::left_to_right(egui::Align::Center);
                    let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(area).layout(layout));
                    let label = ui.add(egui::Label::new(cell).truncate());
                    if x0 == starts[0] && !full.is_empty() {
                        label.on_hover_text(full);
                    }
                }
                let tick = egui::Rect::from_min_size(rect.min, egui::vec2(32., height));
                (rect, tick.with_min_x(inner.left()))
            };
            let head = |t: &str| {
                RichText::new(t)
                    .size(11.)
                    .extra_letter_spacing(1.)
                    .color(p.muted)
            };
            let (top, tick) = row(ui, 24., [head("File"), head("Size"), head("Note")], "");
            let mut all = skipped.is_empty();
            let some = !all && skipped.len() < plan.files.len();
            let every = egui::Checkbox::without_text(&mut all).indeterminate(some);
            if ui
                .put(tick, every)
                .on_hover_text("Choose all or none")
                .clicked()
            {
                // From a partial choice, the first click chooses everything.
                skipped.clear();
                if !all && !some {
                    skipped.extend(plan.files.iter().map(|f| f.id));
                }
            }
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
                        let mut wanted = !skipped.contains(&file.id);
                        let shade = |c| if wanted { c } else { p.muted };
                        let cells = [
                            RichText::new(shorten(&file.name, fits))
                                .monospace()
                                .color(shade(p.file)),
                            RichText::new(size(file.len)).color(shade(p.text)),
                            RichText::new(note).color(shade(color)),
                        ];
                        let (_, tick) = row(ui, 22., cells, &file.name);
                        let tick = ui.put(tick, egui::Checkbox::without_text(&mut wanted));
                        tick.widget_info(|| {
                            egui::WidgetInfo::selected(
                                egui::Role::CheckBox,
                                true,
                                wanted,
                                &file.name,
                            )
                        });
                        if tick.clicked() {
                            if wanted {
                                skipped.remove(&file.id);
                            } else {
                                skipped.insert(file.id);
                            }
                        }
                    }
                });
        });
}

pub fn review_panel(
    ui: &mut egui::Ui,
    plan: &Review,
    folder: &Path,
    overwrite: &mut bool,
    skipped: &mut HashSet<usize>,
) {
    let choice = plan.choice(skipped);
    let mut facts = if skipped.is_empty() {
        count(choice.files, "file")
    } else {
        format!("{} of {}", choice.files, count(plan.files.len(), "file"))
    };
    facts += &format!(" · {}", size(choice.bytes));
    if let Some(free) = plan.free {
        facts += &format!(" · {} free on this disk", size(free));
    }
    ui.weak(facts);
    ui.horizontal(|ui| {
        ui.label("Save to");
        path_label(ui, folder);
    });
    let risky = |risk| {
        let chosen = plan.files.iter().filter(|f| !skipped.contains(&f.id));
        chosen.filter(|f| f.risk == Some(risk)).count()
    };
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
    if let Some(free) = plan.free.filter(|free| *free < choice.needed) {
        let text = format!(
            "Not enough disk space: {} needed, {} free.",
            size(choice.needed),
            size(free)
        );
        banner(ui, Tone::Warning, &text, |_| {});
    }
    if let Some(most) = plan.most.filter(|most| *most < choice.files) {
        let text = format!(
            "This system lets the app download only {} at once. Choose fewer.",
            count(most, "file")
        );
        banner(ui, Tone::Warning, &text, |_| {});
    }
    if choice.existing > 0 {
        let text = format!(
            "{} already in this folder. Parts that do not match this torrent will be replaced.",
            count(choice.existing, "file")
        );
        banner(ui, Tone::Warning, &text, |ui| {
            ui.checkbox(
                overwrite,
                "These are from an earlier download of this torrent",
            );
        });
    }
    file_table(ui, plan, skipped);
}

#[test]
fn shortened_names_keep_their_ending() {
    assert_eq!(shorten("short.txt", 20), "short.txt");
    let short = shorten(&format!("{}.jpg.exe", "é".repeat(300)), 40);
    assert_eq!(short.chars().count(), 40);
    assert!(short.ends_with(".jpg.exe"));
}

#[test]
fn only_offered_speeds_are_restored() {
    let read = |text: &str| saved_speed(Some(text.into()));
    assert_eq!(read(&MIB.to_string()), NonZeroU32::new(MIB));
    for bad in ["0", "1", "-5", "fast", ""] {
        assert_eq!(read(bad), None);
    }
    assert_eq!(saved_speed(None), None);
    assert_eq!(speed(NonZeroU32::new(250 * 1024)), "250 KiB/s");
    assert_eq!(speed(NonZeroU32::new(5 * MIB)), "5 MiB/s");
}
