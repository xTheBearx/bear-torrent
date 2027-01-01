//! Tests of the checks on names, files and programs.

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
fn accented_names_compare_alike_on_a_mac() {
    assert_eq!(mac_key("\u{e9}.TXT"), mac_key("e\u{301}.txt"));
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
    let many = vec![vec!["a".into()]; MAX_FILES + 1];
    assert!(check_paths(&many, false).is_err());
}

#[test]
fn existing_files_are_protected() {
    let dir = tempfile::tempdir().unwrap();
    let at = |p: &str| dir.path().join(p);
    fs::write(at("part"), [0; 10]).unwrap();
    fs::create_dir(at("folder")).unwrap();
    let mut folders = HashSet::new();
    let mut check =
        |p: &str, len| check_disk(dir.path(), Path::new(p), len, &mut folders);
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
    for macros in ["a.xlsb", "a.xla", "a.sldm", "a.doc", "a.XLS"] {
        assert_eq!(risk(macros), Some(Risk::Program), "{macros}");
    }
    assert_eq!(risk("movie.mp4.exe"), Some(Risk::Disguised));
    assert_eq!(risk("movie.mp4 .scr"), Some(Risk::Disguised));
    assert_eq!(risk("movie                    .exe"), Some(Risk::Disguised));
    for fine in ["movie.mp4", "linux.iso", "README", "exe", "v1.2.tar.gz"] {
        assert_eq!(risk(fine), None, "{fine}");
    }
}

#[test]
fn shown_text_is_one_safe_line() {
    assert_eq!(clean("a\n\n b\u{202e}c"), "a bc");
    assert_eq!(clean(&"x".repeat(5000)).chars().count(), 301);
}
