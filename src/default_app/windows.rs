//! Windows file and protocol registrations for portable installations.

use super::{Opens, Outcome};
use anyhow::{ensure, Context, Result};
use std::path::{Path, PathBuf};
use windows_sys::Win32::{
    System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED},
    System::Registry::{
        RegGetValueW, RegSetKeyValueW, HKEY, HKEY_CLASSES_ROOT,
        HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ,
    },
    UI::{
        Shell::{
            AssocQueryStringW, SHChangeNotify, ShellExecuteW,
            ASSOCSTR_EXECUTABLE, SHCNE_ASSOCCHANGED, SHCNF_IDLIST,
        },
        WindowsAndMessaging::SW_SHOWNORMAL,
    },
};

const CLASSES: &str = r"Software\Classes";
const CAPABILITIES: &str = r"Software\BearTorrent\Capabilities";

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn narrow(text: &[u16]) -> String {
    let end = text.iter().position(|c| *c == 0).unwrap_or(text.len());
    String::from_utf16_lossy(&text[..end])
}

/// The text of a value, or nothing if there is none.
fn read(root: HKEY, key: &str) -> Option<String> {
    let mut text = vec![0u16; 2048];
    let mut bytes = (text.len() * 2) as u32;
    // SAFETY: the names end in 0, and `bytes` says how much fits in `text`.
    let result = unsafe {
        RegGetValueW(
            root,
            wide(key).as_ptr(),
            std::ptr::null(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            text.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    (result == 0)
        .then(|| narrow(&text))
        .filter(|t| !t.is_empty())
}

/// Set a value for this user. The key is made if needed.
fn write(key: &str, name: &str, value: &str) -> Result<()> {
    let text = wide(value);
    // SAFETY: all three end in 0, and the length covers `text` with its
    // end.
    let result = unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            wide(key).as_ptr(),
            wide(name).as_ptr(),
            REG_SZ,
            text.as_ptr().cast(),
            (text.len() * 2) as u32,
        )
    };
    ensure!(result == 0, "Windows did not save the setting ({result})");
    Ok(())
}

/// The program in a command such as `"C:\a b.exe" "%1"`.
pub fn program(command: &str) -> PathBuf {
    let command = command.trim_start();
    match command.strip_prefix('"') {
        Some(rest) => rest.split('"').next(),
        None => command.split(' ').next(),
    }
    .unwrap_or_default()
    .into()
}

fn is_ours(program: &Path) -> bool {
    let name = program.file_name().map(|n| n.to_ascii_lowercase());
    let this = std::env::current_exe().ok();
    name.is_some_and(|n| n == "bear-torrent.exe") && program.is_file()
        || this.is_some_and(|t| t == program)
}

/// The program that Windows starts, with everything the user chose.
fn opener(kind: &str) -> Option<PathBuf> {
    let mut text = vec![0u16; 2048];
    let mut len = text.len() as u32;
    // SAFETY: the names end in 0, and `len` says how much fits in `text`.
    let result = unsafe {
        AssocQueryStringW(
            0,
            ASSOCSTR_EXECUTABLE,
            wide(kind).as_ptr(),
            wide("open").as_ptr(),
            text.as_mut_ptr(),
            &mut len,
        )
    };
    (result == 0).then(|| narrow(&text).into())
}

pub fn now() -> Opens {
    let ours = |kind| opener(kind).is_some_and(|p| is_ours(&p));
    Opens {
        magnet: ours("magnet"),
        torrent: ours(".torrent"),
    }
}

fn command(class: &str) -> Option<String> {
    read(HKEY_CURRENT_USER, &format!(r"{class}\shell\open\command"))
}

fn class(kind: &str) -> String {
    format!(r"{CLASSES}\BearTorrent.{kind}")
}

fn register_classes() -> Result<()> {
    let known = |kind: &str| {
        command(&class(kind)).is_some_and(|c| is_ours(&program(&c)))
    };
    if !known("Magnet") || !known("Torrent") {
        let exe = std::env::current_exe()?;
        let exe = exe
            .to_str()
            .context("the app's folder has an unusual name")?;
        for kind in ["Magnet", "Torrent"] {
            let class = class(kind);
            write(&class, "", &format!("Bear Torrent ({kind})"))?;
            write(
                &format!(r"{class}\DefaultIcon"),
                "",
                &format!("\"{exe}\",0"),
            )?;
            let open = format!("\"{exe}\" \"%1\"");
            write(&format!(r"{class}\shell\open\command"), "", &open)?;
        }
    }
    Ok(())
}

fn register_capabilities() -> Result<()> {
    write(&class("Magnet"), "URL Protocol", "")?;
    write(
        &format!(r"{CLASSES}\.torrent\OpenWithProgids"),
        "BearTorrent.Torrent",
        "",
    )?;
    write(CAPABILITIES, "ApplicationName", "Bear Torrent")?;
    let about = "Open magnet links and BitTorrent files";
    write(CAPABILITIES, "ApplicationDescription", about)?;
    write(
        &format!(r"{CAPABILITIES}\URLAssociations"),
        "magnet",
        "BearTorrent.Magnet",
    )?;
    let files = format!(r"{CAPABILITIES}\FileAssociations");
    write(&files, ".torrent", "BearTorrent.Torrent")?;
    write(
        r"Software\RegisteredApplications",
        "Bear Torrent",
        CAPABILITIES,
    )?;
    Ok(())
}

fn set_unclaimed() -> Result<()> {
    // Take what no program that is still there has taken, for this user or
    // for all.
    let find = |key: &str| {
        let own = read(HKEY_CURRENT_USER, &format!(r"{CLASSES}\{key}"));
        own.or_else(|| read(HKEY_CLASSES_ROOT, key))
    };
    let free = |class: &str| {
        let open = find(&format!(r"{class}\shell\open\command"));
        open.is_none_or(|c| {
            let program = program(&c);
            program.is_absolute() && !program.is_file()
        })
    };
    if free("magnet") {
        let magnet = format!(r"{CLASSES}\magnet");
        let open = command(&class("Magnet")).context("the entry is missing")?;
        write(&magnet, "", "URL:Magnet")?;
        write(&magnet, "URL Protocol", "")?;
        write(&format!(r"{magnet}\shell\open\command"), "", &open)?;
    }
    if find(".torrent").is_none_or(|owner| free(&owner)) {
        write(&format!(r"{CLASSES}\.torrent"), "", "BearTorrent.Torrent")?;
    }
    Ok(())
}

/// The same entries as the installers make, for a copy that was only
/// unpacked.
fn register() -> Result<()> {
    register_classes()?;
    register_capabilities()?;
    set_unclaimed()?;
    // SAFETY: this event has no further data.
    unsafe {
        let event = SHCNE_ASSOCCHANGED as i32;
        SHChangeNotify(event, SHCNF_IDLIST, std::ptr::null(), std::ptr::null());
    }
    Ok(())
}

fn settings_page() -> Result<()> {
    let page = wide("ms-settings:defaultapps?registeredAppUser=Bear%20Torrent");
    let none = std::ptr::null();
    // SAFETY: the texts end in 0, and the others may be left out.
    // Opening a page of Settings needs COM, which this thread has not
    // started yet.
    let result = unsafe {
        let com =
            CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32)
                >= 0;
        let window = std::ptr::null_mut();
        let result = ShellExecuteW(
            window,
            wide("open").as_ptr(),
            page.as_ptr(),
            none,
            none,
            SW_SHOWNORMAL,
        );
        if com {
            CoUninitialize();
        }
        result
    };
    ensure!(
        result as isize > 32,
        "Windows did not open its Default apps page"
    );
    Ok(())
}

/// Windows lets only the user replace another program.
pub fn become_default() -> Result<Outcome> {
    register()?;
    if now().all() {
        return Ok(Outcome::Done);
    }
    settings_page()?;
    Ok(Outcome::AskedSystem)
}

#[test]
fn programs_are_found_in_commands() {
    for (command, path) in [
        (r#""C:\a b\x.exe" "%1""#, r"C:\a b\x.exe"),
        (r"C:\x.exe %1", r"C:\x.exe"),
        ("", ""),
        ("\"", ""),
    ] {
        assert_eq!(program(command), Path::new(path));
    }
    assert!(!is_ours(Path::new(r"C:\missing\bear-torrent.exe")));
    assert!(is_ours(&std::env::current_exe().unwrap()));
}
