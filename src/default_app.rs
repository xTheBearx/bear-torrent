//! Asks the system to open magnet links and .torrent files with Bear Torrent.

/// What the system opens with Bear Torrent now.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Opens {
    pub magnet: bool,
    pub torrent: bool,
}

impl Opens {
    pub fn all(self) -> bool {
        self.magnet && self.torrent
    }
}

/// How an attempt went.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Outcome {
    Done,
    /// Only the user can go on, in the system's settings, which are open now.
    #[cfg_attr(not(windows), allow(dead_code))]
    AskedSystem,
}

pub use system::{become_default, now};

#[cfg(windows)]
mod system {
    use super::{Opens, Outcome};
    use anyhow::{ensure, Context, Result};
    use std::path::{Path, PathBuf};
    use windows_sys::Win32::{
        System::Com::{
            CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED,
        },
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

    /// The same entries as the installers make, for a copy that was only
    /// unpacked.
    fn register() -> Result<()> {
        let command = |class: &str| {
            read(HKEY_CURRENT_USER, &format!(r"{class}\shell\open\command"))
        };
        let class = |kind: &str| format!(r"{CLASSES}\BearTorrent.{kind}");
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
            let open =
                command(&class("Magnet")).context("the entry is missing")?;
            write(&magnet, "", "URL:Magnet")?;
            write(&magnet, "URL Protocol", "")?;
            write(&format!(r"{magnet}\shell\open\command"), "", &open)?;
        }
        if find(".torrent").is_none_or(|owner| free(&owner)) {
            write(&format!(r"{CLASSES}\.torrent"), "", "BearTorrent.Torrent")?;
        }
        // SAFETY: this event has no further data.
        unsafe {
            let event = SHCNE_ASSOCCHANGED as i32;
            SHChangeNotify(
                event,
                SHCNF_IDLIST,
                std::ptr::null(),
                std::ptr::null(),
            );
        }
        Ok(())
    }

    /// Windows lets only the user replace another program.
    pub fn become_default() -> Result<Outcome> {
        register()?;
        if now().all() {
            return Ok(Outcome::Done);
        }
        let page =
            wide("ms-settings:defaultapps?registeredAppUser=Bear%20Torrent");
        let none = std::ptr::null();
        // SAFETY: the texts end in 0, and the others may be left out.
        // Opening a page of Settings needs COM, which this thread has not
        // started yet.
        let result = unsafe {
            let com = CoInitializeEx(
                std::ptr::null(),
                COINIT_APARTMENTTHREADED as u32,
            ) >= 0;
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
}

#[cfg(target_os = "macos")]
mod system {
    use super::{Opens, Outcome};
    use anyhow::{ensure, Result};
    use objc2::rc::Retained;
    use objc2_foundation::NSString;

    const APP: &str = "io.github.xthebearx.bear-torrent";
    const FILES: &str = "org.bittorrent.torrent";
    /// Every way of opening a file.
    const ALL_ROLES: u32 = u32::MAX;

    // NSString and CFString are the same object. macOS has newer calls for
    // this, but they answer later, through a block, and these still work.
    #[link(name = "CoreServices", kind = "framework")]
    unsafe extern "C" {
        fn LSCopyDefaultHandlerForURLScheme(scheme: &NSString)
            -> *mut NSString;
        fn LSCopyDefaultRoleHandlerForContentType(
            kind: &NSString,
            role: u32,
        ) -> *mut NSString;
        fn LSSetDefaultHandlerForURLScheme(
            scheme: &NSString,
            app: &NSString,
        ) -> i32;
        fn LSSetDefaultRoleHandlerForContentType(
            kind: &NSString,
            role: u32,
            app: &NSString,
        ) -> i32;
    }

    pub fn now() -> Opens {
        let text = NSString::from_str;
        // SAFETY: both give a string that the caller must release, or nothing.
        let (magnet, torrent) = unsafe {
            (
                Retained::from_raw(LSCopyDefaultHandlerForURLScheme(&text(
                    "magnet",
                ))),
                Retained::from_raw(LSCopyDefaultRoleHandlerForContentType(
                    &text(FILES),
                    ALL_ROLES,
                )),
            )
        };
        // macOS may give the name in lower case.
        let ours = |app: Option<Retained<NSString>>| {
            app.is_some_and(|a| a.to_string().eq_ignore_ascii_case(APP))
        };
        Opens {
            magnet: ours(magnet),
            torrent: ours(torrent),
        }
    }

    pub fn become_default() -> Result<Outcome> {
        let text = NSString::from_str;
        // SAFETY: both only read the strings.
        let results = unsafe {
            [
                LSSetDefaultHandlerForURLScheme(&text("magnet"), &text(APP)),
                LSSetDefaultRoleHandlerForContentType(
                    &text(FILES),
                    ALL_ROLES,
                    &text(APP),
                ),
            ]
        };
        ensure!(
            results == [0, 0],
            "macOS refused. Move Bear Torrent to Applications and open it \
             from there ({results:?})"
        );
        Ok(Outcome::Done)
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod system {
    use super::{Opens, Outcome};
    use anyhow::{bail, ensure, Context, Result};
    use std::{
        env,
        path::{Path, PathBuf},
        process::Command,
    };

    const ENTRY: &str = "bear-torrent.desktop";
    const MAGNET: &str = "x-scheme-handler/magnet";
    const TORRENT: &str = "application/x-bittorrent";

    fn data_home() -> Option<PathBuf> {
        let set = env::var_os("XDG_DATA_HOME").map(PathBuf::from);
        let set = set.filter(|p| p.is_absolute());
        set.or_else(|| Some(env::home_dir()?.join(".local/share")))
    }

    /// The app's entry that desktops use, if the program in it is there.
    fn entry() -> Option<PathBuf> {
        let system = env::var_os("XDG_DATA_DIRS").filter(|d| !d.is_empty());
        let system =
            system.unwrap_or_else(|| "/usr/local/share:/usr/share".into());
        let folders = data_home().into_iter().chain(env::split_paths(&system));
        let path = folders
            .map(|f| f.join("applications").join(ENTRY))
            .find(|p| p.is_file())?;
        let program = program(&std::fs::read_to_string(&path).ok()?)?;
        let there = if program.is_absolute() {
            program.is_file()
        } else {
            let folders = env::var_os("PATH")?;
            env::split_paths(&folders).any(|f| f.join(&program).is_file())
        };
        there.then_some(path)
    }

    /// The program that an entry starts.
    fn program(entry: &str) -> Option<PathBuf> {
        let exec = entry.lines().find_map(|l| l.strip_prefix("Exec="))?;
        let program = match exec.strip_prefix('"') {
            Some(rest) => rest.split('"').next()?,
            None => exec.split(' ').next()?,
        };
        Some(program.into())
    }

    /// The same files as integration/install.sh makes, for a copy that was only
    /// unpacked.
    fn install(exe: &Path) -> Result<()> {
        let path = exe
            .to_str()
            .context("the app's folder has an unusual name")?;
        // These have a meaning of their own in an entry.
        ensure!(
            !path.contains(['"', '$', '`', '\\', '%', '\n']),
            "the app's folder has an unusual name"
        );
        let entry = include_str!("../packaging/bear-torrent.desktop");
        let entry =
            entry.replace("Exec=bear-torrent ", &format!("Exec=\"{path}\" "));
        let data = data_home().context("there is no home folder")?;
        let icons = data.join("icons/hicolor/256x256/apps");
        let entries = data.join("applications");
        std::fs::create_dir_all(&icons)?;
        std::fs::create_dir_all(&entries)?;
        let icon = include_bytes!("../assets/bear-torrent.png");
        std::fs::write(icons.join("bear-torrent.png"), icon)?;
        std::fs::write(entries.join(ENTRY), entry)?;
        // Helps older desktops. Not every system has it.
        let _ = Command::new("update-desktop-database")
            .arg(entries)
            .output();
        Ok(())
    }

    fn xdg_mime(args: &[&str]) -> Result<String> {
        let out = Command::new("xdg-mime")
            .args(args)
            .output()
            .context("xdg-mime is missing. Install the package xdg-utils")?;
        if !out.status.success() {
            let error = String::from_utf8_lossy(&out.stderr);
            bail!("xdg-mime failed: {}", crate::safety::clean(error.trim()));
        }
        Ok(String::from_utf8_lossy(&out.stdout).trim().into())
    }

    pub fn now() -> Opens {
        if entry().is_none() {
            return Opens::default();
        }
        let ours = |kind| {
            xdg_mime(&["query", "default", kind]).is_ok_and(|app| app == ENTRY)
        };
        Opens {
            magnet: ours(MAGNET),
            torrent: ours(TORRENT),
        }
    }

    pub fn become_default() -> Result<Outcome> {
        if entry().is_none() {
            install(&env::current_exe()?)?;
        }
        xdg_mime(&["default", ENTRY, MAGNET, TORRENT])?;
        ensure!(now().all(), "the desktop kept another app");
        Ok(Outcome::Done)
    }

    #[test]
    fn programs_are_found_in_entries() {
        let read = |exec: &str| {
            program(&format!("[Desktop Entry]\nName=x\nExec={exec}\n"))
        };
        assert_eq!(read("bear-torrent %u"), Some("bear-torrent".into()));
        assert_eq!(read("\"/a b/bear\" %u"), Some("/a b/bear".into()));
        assert_eq!(program("Name=x"), None);
    }
}

/// Whether the system accepts the question at all.
#[test]
fn the_system_can_be_asked() {
    let _: Opens = now();
    let _: fn() -> anyhow::Result<Outcome> = become_default;
}
