//! Pieces of the window that show or change one thing.

use crate::{
    controls::{note, table_title, tick, Columns, Tone},
    safety::Risk,
    theme::{colors, LIST_ROW, TABLE_HEADER},
    transfer::{Choice, Review, ReviewFile},
};
use eframe::egui::{self, RichText};
use std::{collections::HashSet, num::NonZeroU32, path::Path};

const MIB: u32 = 1024 * 1024;
/// The speed limits offered, in bytes per second. The engine sends blocks of 16
/// KiB, so it needs at least that.
pub const SPEEDS: [u32; 8] = [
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
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut n = bytes as f64 / 1024.;
    for unit in ["KiB", "MiB", "GiB", "TiB"] {
        if n < 1024. || unit == "TiB" {
            return format!("{n:.1} {unit}");
        }
        n /= 1024.;
    }
    unreachable!()
}

/// Report whether the file manager started. It can stay open indefinitely,
/// so reap the child independently of the request to show the folder.
pub fn open_folder(folder: &Path) -> bool {
    open(folder.as_os_str())
}

/// The same for a page in the browser.
pub fn open_page(url: &str) -> bool {
    open(url.as_ref())
}

fn open(what: &std::ffi::OsStr) -> bool {
    let program = if cfg!(windows) {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    let Ok(mut child) = std::process::Command::new(program).arg(what).spawn()
    else {
        return false;
    };
    std::thread::spawn(move || child.wait());
    true
}

pub fn count(n: usize, noun: &str) -> String {
    format!("{n} {noun}{}", if n == 1 { "" } else { "s" })
}

pub fn speed(limit: Option<NonZeroU32>) -> String {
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

/// One line that shortens to fit and shows the full path on hover.
pub fn path_label(ui: &mut egui::Ui, path: &Path) {
    let text = path.display().to_string();
    let shown = RichText::new(&text).monospace().color(colors(ui).name);
    ui.add(egui::Label::new(shown).truncate())
        .on_hover_text(text);
}

/// Shorten in the middle, so that the ending that says what a file is stays in
/// view.
pub fn shorten(text: &str, max: usize) -> String {
    let len = text.chars().count();
    if len <= max {
        return text.into();
    }
    let end = (max / 2).min(24);
    let start: String =
        text.chars().take(max.saturating_sub(end + 1)).collect();
    let rest: String = text.chars().skip(len - end).collect();
    format!("{start}…{rest}")
}

struct FileTable {
    width: f32,
    fits: usize,
}

impl FileTable {
    fn row(
        &self,
        ui: &mut egui::Ui,
        height: f32,
    ) -> (egui::Rect, egui::Response, egui::Rect, Columns) {
        let size = egui::vec2(self.width, height);
        let (rect, response) =
            ui.allocate_exact_size(size, egui::Sense::hover());
        let tick = egui::Rect::from_min_size(rect.min, egui::vec2(26., height));
        let tick = tick.translate(egui::vec2(8., 0.));
        let cells =
            Columns::new(rect.with_min_x(rect.left() + 22.), &[90., 140.]);
        (rect, response, tick, cells)
    }

    fn toggle_all(plan: &Review, skipped: &mut HashSet<usize>) {
        if skipped.is_empty() {
            skipped.extend(plan.files.iter().map(|f| f.id));
        } else {
            // From a partial choice, the first click chooses everything.
            skipped.clear();
        }
    }

    fn heading(
        &self,
        ui: &mut egui::Ui,
        plan: &Review,
        skipped: &mut HashSet<usize>,
    ) -> Columns {
        let p = colors(ui);
        let (top, _, at, cells) = self.row(ui, TABLE_HEADER);
        ui.painter().rect_filled(top, 0., p.chrome);
        for (title, cell) in ["File", "Size", "Note"].into_iter().zip(&cells.0)
        {
            table_title(ui, *cell, title);
        }
        let some = !skipped.is_empty() && skipped.len() < plan.files.len();
        let state = (!some).then_some(skipped.is_empty());
        let mut inner = ui.new_child(
            egui::UiBuilder::new().max_rect(at.with_min_y(top.top() + 3.)),
        );
        let every = tick(&mut inner, state, "", "All files");
        if every.on_hover_text("Choose all or none").clicked() {
            Self::toggle_all(plan, skipped);
        }
        let line = egui::Stroke::new(1., p.border);
        ui.painter().hline(top.x_range(), top.bottom(), line);
        cells
    }

    fn file_row(
        &self,
        ui: &mut egui::Ui,
        file: &ReviewFile,
        skipped: &mut HashSet<usize>,
    ) {
        let wanted = !skipped.contains(&file.id);
        let (rect, response, at, cells) = self.row(ui, LIST_ROW);
        self.paint(ui, (rect, cells), file, wanted);
        if let Some(why) = &file.conflict {
            response.on_hover_text(format!("{}\n{why}", file.name));
        } else {
            response.on_hover_text(&file.name);
        }
        let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(at));
        if tick(&mut inner, Some(wanted), "", &file.name).clicked() {
            if wanted {
                skipped.insert(file.id);
            } else {
                skipped.remove(&file.id);
            }
        }
    }

    fn paint(
        &self,
        ui: &egui::Ui,
        (rect, cells): (egui::Rect, Columns),
        file: &ReviewFile,
        wanted: bool,
    ) {
        let p = colors(ui);
        let (note, color) = file_note(ui, file);
        let over = ui.rect_contains_pointer(rect);
        if over {
            ui.painter().rect_filled(rect, 0., p.hover);
        }
        let shade = |c| match (wanted, over) {
            // Muted and colored words are hard to read on this color.
            (_, true) => p.text,
            (true, false) => c,
            (false, false) => p.muted,
        };
        let name = RichText::new(shorten(&file.name, self.fits)).monospace();
        let named = if wanted { p.name } else { shade(p.name) };
        cells.text(ui, 0, name, named);
        cells.text(ui, 1, size(file.len).into(), shade(p.text));
        cells.text(ui, 2, note.into(), shade(color));
    }
}

fn file_note(
    ui: &egui::Ui,
    file: &ReviewFile,
) -> (&'static str, egui::Color32) {
    let p = colors(ui);
    match (file.risk, file.exists) {
        _ if file.conflict.is_some() => ("⚠ File conflict", p.fail),
        (Some(Risk::Disguised), _) => ("⚠ Disguised program", p.fail),
        (Some(Risk::Program), _) => ("⚠ Program", p.warn),
        (None, true) => ("Already here", p.muted),
        (None, false) => ("", p.muted),
    }
}

fn file_table(ui: &mut egui::Ui, plan: &Review, skipped: &mut HashSet<usize>) {
    let p = colors(ui);
    let inside = egui::Frame::new()
        .fill(p.panel)
        .stroke(egui::Stroke::new(1., p.border));
    inside.show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.;
        let width = ui.available_width();
        let mono = egui::TextStyle::Monospace.resolve(ui.style());
        let letter = ui.painter().layout_no_wrap("0".into(), mono, p.text);
        let mut table = FileTable { width, fits: 0 };
        let cells = table.heading(ui, plan, skipped);
        table.fits =
            ((cells.0[0].width() - 28.) / letter.size().x).max(12.) as usize;
        egui::ScrollArea::vertical()
            .id_salt("files")
            .auto_shrink([false, true])
            .max_height((ui.available_height() - 2.).max(3. * LIST_ROW))
            .show_rows(ui, LIST_ROW, plan.files.len(), |ui, rows| {
                for file in &plan.files[rows] {
                    table.file_row(ui, file, skipped);
                }
            });
    });
}

pub fn review_panel(
    ui: &mut egui::Ui,
    plan: &Review,
    folder: &Path,
    (overwrite, skipped): (&mut bool, &mut HashSet<usize>),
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

    program_warning(ui, &choice);
    capacity_warnings(ui, plan, &choice);
    existing_warning(ui, &choice, overwrite);
    file_table(ui, plan, skipped);
}

fn program_warning(ui: &mut egui::Ui, choice: &Choice) {
    if choice.disguised > 0 {
        let who = match choice.disguised {
            1 => "1 program is".into(),
            n => format!("{n} programs are"),
        };
        let text = format!(
            "{who} pretending to be another kind of file. This is a common \
             way to spread malware."
        );
        note(ui, Tone::Danger, &text, None);
    } else if choice.programs > 0 {
        let text = format!(
            "{} can run code when opened. Open programs only if you trust the \
             source.",
            count(choice.programs, "file")
        );
        note(ui, Tone::Warning, &text, None);
    }
}

fn capacity_warnings(ui: &mut egui::Ui, plan: &Review, choice: &Choice) {
    if let Some(free) = plan.free.filter(|free| *free < choice.needed) {
        let text = format!(
            "Not enough disk space: {} needed, {} free.",
            size(choice.needed),
            size(free)
        );
        note(ui, Tone::Warning, &text, None);
    }
    if let Some(most) = plan.most.filter(|most| *most < choice.files) {
        let text = format!(
            "This system lets the app download only {} at once. Choose fewer.",
            count(most, "file")
        );
        note(ui, Tone::Warning, &text, None);
    }
}

fn existing_warning(ui: &mut egui::Ui, choice: &Choice, overwrite: &mut bool) {
    if choice.conflicts > 0 {
        let text = format!(
            "{} with conflicts. Deselect them or choose another folder.",
            count(choice.conflicts, "file")
        );
        note(ui, Tone::Danger, &text, None);
    } else if choice.existing > 0 {
        let text = format!(
            "{} already in this folder. Parts that do not match this torrent \
             will be replaced.",
            count(choice.existing, "file")
        );
        note(ui, Tone::Warning, &text, None);
        let sure = "These are from an earlier download of this torrent";
        if tick(ui, Some(*overwrite), sure, sure).clicked() {
            *overwrite = !*overwrite;
        }
    }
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

#[test]
fn select_all_uses_original_ids_across_a_partial_review() {
    let files = [7, 3, 11]
        .map(|id| ReviewFile {
            id,
            name: format!("file {id}"),
            len: 2,
            needed: 2,
            exists: false,
            risk: None,
            conflict: None,
        })
        .into();
    let plan = Review {
        files,
        ..Default::default()
    };
    let mut skipped = HashSet::from([3]);
    FileTable::toggle_all(&plan, &mut skipped);
    assert!(skipped.is_empty());
    FileTable::toggle_all(&plan, &mut skipped);
    assert_eq!(skipped, HashSet::from([3, 7, 11]));
    assert_eq!(plan.choice(&skipped).files, 0);
    FileTable::toggle_all(&plan, &mut skipped);
    assert_eq!(plan.choice(&skipped).files, 3);
}
