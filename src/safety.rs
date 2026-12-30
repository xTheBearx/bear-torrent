//! Checks on what a torrent wants to write. Everything in a torrent, including
//! its file names, is chosen by whoever made it.

use anyhow::{ensure, Context, Result};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

/// A refusal remains recognizable even if presentation text or error context
/// changes.
#[derive(Debug)]
pub struct Blocked(pub String);

impl std::fmt::Display for Blocked {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Blocked for safety: {}", self.0)
    }
}

impl std::error::Error for Blocked {}

const MAX_FILES: usize = 100_000;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Risk {
    /// Runs code when opened.
    Program,
    /// A program named to look like something else, such as `photo.jpg.exe`.
    Disguised,
}

/// Characters that hide or reorder text on screen.
fn deceptive(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

/// Text from peers, trackers or a torrent made safe to show on one line.
pub fn clean(text: &str) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out: String =
        line.chars().filter(|c| !deceptive(*c)).take(300).collect();
    if out.len() < line.len() && out.chars().count() == 300 {
        out.push('…');
    }
    out
}

fn check_name(name: &str, windows: bool) -> Result<()> {
    let shown = clean(name);
    ensure!(
        !name.is_empty() && name != "." && name != "..",
        Blocked("a file in this torrent has no usable name.".into())
    );
    ensure!(
        !name.contains(['/', '\\']),
        Blocked(format!("the name “{shown}” contains a folder separator."))
    );
    ensure!(
        !name.chars().any(deceptive),
        Blocked(format!(
            "the name “{shown}” contains hidden characters that disguise it."
        ))
    );
    ensure!(
        name.len() <= 255,
        Blocked("a file name in this torrent is too long.".into())
    );
    if windows {
        check_windows_name(name, &shown)?;
    }
    Ok(())
}

fn check_windows_name(name: &str, shown: &str) -> Result<()> {
    // Windows treats these as devices, other drives, hidden streams,
    // special folders or a different file from the one named.
    let stem = name.split('.').next().unwrap_or(name).trim_end();
    let stem = stem.to_uppercase();
    let numbered = |prefix| {
        stem.strip_prefix(prefix).is_some_and(|n: &str| {
            n.chars().count() == 1
                && n.contains(|c: char| "123456789¹²³".contains(c))
        })
    };
    let device =
        matches!(&*stem, "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
            || numbered("COM")
            || numbered("LPT");
    ensure!(
        !device
            && !name.contains(['<', '>', ':', '"', '|', '?', '*'])
            && !name.ends_with(['.', ' '])
            && !name.contains(".{"),
        Blocked(format!(
            "Windows cannot safely save a file named “{shown}”."
        ))
    );
    Ok(())
}

fn path_key(parts: &[String], windows: bool) -> String {
    let path = parts.join("/");
    // Windows and macOS would save A.txt and a.txt to the same file.
    if windows || cfg!(target_os = "macos") {
        path.to_lowercase()
    } else {
        path
    }
}

fn check_parts(parts: &[String], windows: bool) -> Result<()> {
    ensure!(!parts.is_empty(), Blocked("a file has no name.".into()));
    for part in parts {
        check_name(part, windows)?;
    }
    // In a home folder these are settings, some of which run at login.
    ensure!(
        !parts[0].starts_with('.'),
        Blocked(format!(
            "“{}” would be a hidden file or folder, which can change your \
                 settings.",
            clean(&parts[0])
        ))
    );
    Ok(())
}

/// Check every path the torrent would create, given as its parts below the
/// download folder.
pub fn check_paths(paths: &[Vec<String>], windows: bool) -> Result<()> {
    ensure!(
        paths.len() <= MAX_FILES,
        Blocked(format!("this torrent has more than {MAX_FILES} files."))
    );
    let key = |parts: &[String]| path_key(parts, windows);
    let mut files = HashSet::new();
    for parts in paths {
        check_parts(parts, windows)?;
        ensure!(
            files.insert(key(parts)),
            Blocked(format!(
                "two files in this torrent share the name “{}”.",
                clean(&parts.join("/"))
            ))
        );
    }
    for parts in paths {
        for end in 1..parts.len() {
            ensure!(
                !files.contains(&key(&parts[..end])),
                Blocked(format!(
                    "“{}” is both a file and a folder.",
                    clean(&parts[..end].join("/"))
                ))
            );
        }
    }
    Ok(())
}

/// The engine keeps every file open. Most Linux systems allow 1024 until asked
/// for more. This is how many a torrent can use.
#[cfg(unix)]
pub fn most_open_files() -> usize {
    const SPARE: u64 = 256; // Peers, trackers and the window itself.
    let limit =
        rlimit::increase_nofile_limit(MAX_FILES as u64 + SPARE).unwrap_or(1024);
    limit.saturating_sub(SPARE).try_into().unwrap_or(usize::MAX)
}

fn check_parents(
    base: &Path,
    path: &Path,
    folders: &mut HashSet<PathBuf>,
    shown: &str,
) -> Result<()> {
    for parent in path.ancestors().skip(1) {
        if parent.as_os_str().is_empty() || folders.contains(parent) {
            continue;
        }
        match base.join(parent).symlink_metadata() {
            Ok(meta) => ensure!(
                meta.is_dir(),
                Blocked(format!(
                    "“{}” in the download folder is a link or a file, not a \
                     folder.",
                    clean(&parent.display().to_string())
                ))
            ),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => {
                return Err(e)
                    .with_context(|| format!("Cannot check “{shown}”"));
            }
        }
        folders.insert(parent.to_path_buf());
    }
    Ok(())
}

fn check_existing(
    meta: &std::fs::Metadata,
    len: u64,
    shown: &str,
) -> Result<()> {
    // Writing through a link would change a file somewhere else.
    ensure!(
        meta.is_file(),
        Blocked(format!(
            "“{shown}” already exists and is not a normal file."
        ))
    );
    // An unfinished download is never larger than the real file.
    ensure!(
        meta.len() <= len,
        Blocked(format!(
            "“{shown}” already exists and is a different, larger \
                     file. Move it or choose another folder."
        ))
    );
    Ok(())
}

/// Check one destination without following links. Share only successful parent
/// checks between files in a single review, never across different reviews.
pub fn check_disk(
    base: &Path,
    path: &Path,
    len: u64,
    folders: &mut HashSet<PathBuf>,
) -> Result<Option<std::fs::Metadata>> {
    let shown = clean(&path.display().to_string());
    check_parents(base, path, folders, &shown)?;
    match base.join(path).symlink_metadata() {
        Ok(meta) => {
            check_existing(&meta, len, &shown)?;
            Ok(Some(meta))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e).with_context(|| format!("Cannot check “{shown}”")),
    }
}

const PROGRAMS: &[&str] = &[
    // Windows
    "exe",
    "com",
    "scr",
    "pif",
    "bat",
    "cmd",
    "ps1",
    "psm1",
    "vbs",
    "vbe",
    "js",
    "jse",
    "wsf",
    "wsh",
    "hta",
    "msi",
    "msp",
    "msix",
    "appx",
    "appinstaller",
    "cpl",
    "dll",
    "sys",
    "reg",
    "lnk",
    "url",
    "inf",
    "scf",
    "chm",
    "jar",
    "gadget",
    "application",
    "library-ms",
    "search-ms",
    "settingcontent-ms",
    "msc",
    "xll",
    "one",
    "diagcab",
    "rdp",
    // Documents with macros
    "docm",
    "dotm",
    "xlsm",
    "xltm",
    "xlam",
    "pptm",
    "potm",
    "ppam",
    "ppsm",
    // Linux and macOS
    "sh",
    "bash",
    "run",
    "desktop",
    "appimage",
    "deb",
    "rpm",
    "flatpakref",
    "snap",
    "py",
    "pl",
    "command",
    "app",
    "dmg",
    "pkg",
    "apk",
];
const HARMLESS: &[&str] = &[
    "jpg", "jpeg", "png", "gif", "webp", "bmp", "mp4", "mkv", "avi", "mov",
    "webm", "wmv", "mp3", "flac", "ogg", "wav", "m4a", "pdf", "epub", "txt",
    "nfo", "srt", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "zip", "rar",
    "7z", "iso", "html",
];
pub fn risk(name: &str) -> Option<Risk> {
    let name = name.trim_end_matches(['.', ' ']).to_lowercase();
    if name == "desktop.ini" {
        return Some(Risk::Program);
    }
    let (stem, last) = name.rsplit_once('.')?;
    if !PROGRAMS.contains(&last) {
        return None;
    }
    let inner = stem.trim_end().rsplit_once('.').map(|(_, e)| e.trim());
    let disguised =
        inner.is_some_and(|e| HARMLESS.contains(&e)) || stem.contains("    ");
    Some(if disguised {
        Risk::Disguised
    } else {
        Risk::Program
    })
}

/// Tell Windows that files came from the internet, as browsers do, so that it
/// warns before running one. Disks that cannot store the mark are left alone.
#[cfg(windows)]
pub fn mark_from_internet(files: &[PathBuf]) {
    for file in files {
        let mut stream = file.clone().into_os_string();
        stream.push(":Zone.Identifier");
        let _ = std::fs::write(stream, "[ZoneTransfer]\r\nZoneId=3\r\n");
    }
}

#[cfg(all(test, windows))]
pub fn is_marked(file: &Path) -> bool {
    let mut stream = file.as_os_str().to_owned();
    stream.push(":Zone.Identifier");
    std::fs::read_to_string(stream).is_ok_and(|s| s.contains("ZoneId=3"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn paths(list: &[&str]) -> Vec<Vec<String>> {
        list.iter()
            .map(|p| p.split('/').map(String::from).collect())
            .collect()
    }

    #[test]
    fn ordinary_names_are_accepted() {
        let good = paths(&[
            "Show/S01E01 [1080p] (2020).mkv",
            "Show/.nfo/été 日本語 👩‍👩‍👧.txt",
            "Show/a…b & c's, 100%.txt",
            "Show/console.log",
            "Show/com10.txt",
        ]);
        check_paths(&good, true).unwrap();
        check_paths(&good, false).unwrap();
        // Fine on Linux, but not on Windows.
        check_paths(&paths(&["Who? What: A Story"]), false).unwrap();
        let cases = check_paths(&paths(&["a.txt", "A.txt"]), false);
        assert_eq!(cases.is_ok(), !cfg!(target_os = "macos"));
    }

    #[test]
    fn dangerous_names_are_blocked() {
        let long = "x".repeat(256);
        for bad in [
            "..",
            ".",
            "",
            "a/../b",
            "a//b",
            ".bashrc",
            ".config/autostart/x.desktop",
            "photo\u{202e}gpj.exe",
            "a\nb",
            "a\0b",
            "a\\b",
            &long,
        ] {
            let error = check_paths(&paths(&[bad]), false).unwrap_err();
            assert!(error.is::<Blocked>(), "{error}");
            assert!(!error.to_string().chars().any(deceptive));
        }
    }

    #[test]
    fn windows_device_names_are_blocked() {
        for bad in [
            "C:evil.exe",
            "a.txt:hidden",
            "CON",
            "nul.txt",
            "Aux .log",
            "com1",
            "LPT².x",
            "a.",
            "a ",
            "a?",
            "x.{20D04FE0-3AEA-1069-A2D8-08002B30309D}",
        ] {
            assert!(check_paths(&paths(&["ok", bad]), true).is_err(), "{bad}");
        }
    }

    #[test]
    fn path_collisions_and_excess_file_counts_are_blocked() {
        assert!(check_paths(&paths(&["r/A", "r/a"]), true).is_err());
        assert!(check_paths(&paths(&["r/a/b", "r/a"]), false).is_err());
        assert!(
            check_paths(&vec![vec!["a".into()]; MAX_FILES + 1], false).is_err()
        );
    }

    #[test]
    fn existing_files_are_protected() {
        let dir = tempfile::tempdir().unwrap();
        let at = |p: &str| dir.path().join(p);
        fs::write(at("part"), [0; 10]).unwrap();
        fs::create_dir(at("folder")).unwrap();
        let mut folders = HashSet::new();
        let mut check = |p: &str, len| {
            check_disk(dir.path(), Path::new(p), len, &mut folders)
        };
        assert!(check("part", 10).unwrap().is_some());
        assert!(check("new/file", 10).unwrap().is_none());
        assert!(check("part", 9).is_err(), "larger than the torrent's file");
        assert!(check("folder", 10).is_err());
        assert!(check("part/x", 10).is_err());
        assert!(check("part/y", 10).is_err());
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            symlink(at("part"), at("link")).unwrap();
            symlink("/etc", at("away")).unwrap();
            symlink("/nowhere", at("dangling")).unwrap();
            for bad in ["link", "away/x", "away/sub/x", "dangling"] {
                assert!(check(bad, 100).is_err(), "{bad}");
            }
        }
    }

    #[test]
    fn programs_are_recognised() {
        assert_eq!(risk("Setup.EXE"), Some(Risk::Program));
        assert_eq!(risk("run.sh"), Some(Risk::Program));
        assert_eq!(risk("movie.mp4.exe"), Some(Risk::Disguised));
        assert_eq!(risk("movie.mp4 .scr"), Some(Risk::Disguised));
        assert_eq!(
            risk("movie                    .exe"),
            Some(Risk::Disguised)
        );
        for fine in ["movie.mp4", "linux.iso", "README", "exe", "v1.2.tar.gz"] {
            assert_eq!(risk(fine), None, "{fine}");
        }
    }

    #[test]
    fn shown_text_is_one_safe_line() {
        assert_eq!(clean("a\n\n b\u{202e}c"), "a bc");
        assert_eq!(clean(&"x".repeat(5000)).chars().count(), 301);
    }
}
