//! How this copy was installed, and the same way to update it.

use super::Version;
use anyhow::{ensure, Context, Result};
use std::{
    ffi::OsStr,
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::Mutex,
};

const PACKAGED: &str = "/usr/bin/bear-torrent";

#[derive(Clone, PartialEq, Debug)]
pub enum Kind {
    /// The Windows setup program.
    Setup,
    Deb,
    Rpm,
    /// The program that install.sh copied to this place.
    Local(PathBuf),
    /// The Mac app.
    Image,
}

/// What to start when this program has closed.
#[derive(Clone, PartialEq, Debug)]
pub struct Successor {
    program: PathBuf,
    args: &'static [&'static str],
}

#[derive(PartialEq, Debug)]
pub enum Step {
    /// It is installed, and the new program can take over.
    Restart(Successor),
    /// It can be installed only after this program has closed.
    Close(Successor),
    /// The user drags the app from the open disk image.
    Drag,
}

fn same_file(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

fn on_path(name: &str) -> bool {
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path).any(|folder| folder.join(name).is_file())
}

fn answers(program: &str, args: &[&str]) -> bool {
    let mut command = Command::new(program);
    let command = command.args(args).stdin(Stdio::null());
    command.output().is_ok_and(|out| out.status.success())
}

/// Linux says so if it was replaced since it started.
fn this_program() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let old = exe.to_str().and_then(|exe| exe.strip_suffix(" (deleted)"));
    Some(old.map_or(exe.clone(), PathBuf::from))
}

fn on_windows(exe: &Path) -> Option<Kind> {
    let programs = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
    let installed = programs.join("Programs/Bear Torrent/bear-torrent.exe");
    same_file(exe, &installed).then_some(Kind::Setup)
}

fn on_mac(exe: &Path) -> Option<Kind> {
    exe.parent()?
        .ends_with("Contents/MacOS")
        .then_some(Kind::Image)
}

fn on_linux(exe: &Path) -> Option<Kind> {
    if exe == Path::new(PACKAGED) {
        // Changing the system needs an administrator's password.
        if !on_path("pkexec") {
            return None;
        }
        if on_path("apt-get") && answers("dpkg-query", &["-S", PACKAGED]) {
            return Some(Kind::Deb);
        }
        let rpm = on_path("dnf") && answers("rpm", &["-qf", PACKAGED]);
        return rpm.then_some(Kind::Rpm);
    }
    let home = PathBuf::from(std::env::var_os("HOME")?);
    let local = home.join(".local/bin/bear-torrent");
    same_file(exe, &local).then_some(Kind::Local(local))
}

impl Kind {
    /// None for a portable copy or one that someone built.
    pub fn find() -> Option<Self> {
        let exe = this_program()?;
        if cfg!(windows) {
            on_windows(&exe)
        } else if cfg!(target_os = "macos") {
            on_mac(&exe)
        } else {
            on_linux(&exe)
        }
    }

    pub fn file_name(&self, version: Version) -> String {
        let processor = if cfg!(target_arch = "aarch64") {
            "arm64"
        } else {
            "x64"
        };
        let end = match self {
            Self::Setup => format!("windows-{processor}-setup.exe"),
            Self::Deb => format!("linux-{processor}.deb"),
            Self::Rpm => format!("linux-{processor}.rpm"),
            Self::Local(_) => format!("linux-{processor}.tar.gz"),
            Self::Image => "macos.dmg".into(),
        };
        format!("bear-torrent-{version}-{end}")
    }

    /// `file` was checked before.
    pub fn install(self, version: Version, file: &Path) -> Result<Step> {
        let restart = |program: PathBuf| {
            Ok(Step::Restart(Successor { program, args: &[] }))
        };
        let folder = file.parent().context("no folder")?;
        match self {
            Self::Setup => Ok(Step::Close(Successor {
                program: file.into(),
                args: &["/S", "/UPDATE"],
            })),
            Self::Deb => {
                as_administrator("apt-get", file, folder)?;
                restart(PACKAGED.into())
            }
            Self::Rpm => {
                as_administrator("dnf", file, folder)?;
                restart(PACKAGED.into())
            }
            Self::Local(program) => {
                replace(version, file, &program)?;
                restart(program)
            }
            Self::Image => {
                let opened = run("open", &[file.as_ref()], folder)?;
                ensure!(opened.is_empty(), "Could not open the disk image.");
                Ok(Step::Drag)
            }
        }
    }
}

/// Returns why it failed, or nothing. What it says goes to a file, so it can
/// finish even if this program is closed meanwhile.
fn run(program: &str, args: &[&OsStr], folder: &Path) -> Result<String> {
    let log = folder.join("log");
    let output = fs::File::create(&log).context("Could not save the log.")?;
    let errors = output.try_clone().context("Could not save the log.")?;
    let mut command = Command::new(program);
    command.args(args).stdin(Stdio::null());
    let status = command.stdout(output).stderr(errors).status();
    let status =
        status.with_context(|| format!("Could not start {program}."))?;
    if status.success() {
        return Ok(String::new());
    }
    // pkexec says so when nobody allowed it.
    if program == "pkexec" && matches!(status.code(), Some(126 | 127)) {
        return Ok("It needs an administrator's password.".into());
    }
    let text = fs::read(&log).unwrap_or_default();
    let text = String::from_utf8_lossy(&text);
    let line = text.lines().rev().find(|line| !line.trim().is_empty());
    let line = line.unwrap_or("It gave no reason.");
    Ok(crate::safety::clean(line))
}

fn as_administrator(manager: &str, file: &Path, folder: &Path) -> Result<()> {
    let args: [&OsStr; 4] = [
        manager.as_ref(),
        "install".as_ref(),
        "-y".as_ref(),
        file.as_ref(),
    ];
    let failed = run("pkexec", &args, folder)?;
    ensure!(failed.is_empty(), "The update was not installed. {failed}");
    Ok(())
}

/// Swap the program in one step, so there is always a whole one.
fn replace(version: Version, archive: &Path, program: &Path) -> Result<()> {
    let folder = archive.parent().context("no folder")?;
    let name = Kind::Local(program.into()).file_name(version);
    let name = name.trim_end_matches(".tar.gz");
    let inside = format!("{name}/bear-torrent");
    let args: [&OsStr; 5] = [
        "-xzf".as_ref(),
        archive.as_ref(),
        "-C".as_ref(),
        folder.as_ref(),
        inside.as_ref(),
    ];
    let failed = run("tar", &args, folder)?;
    ensure!(failed.is_empty(), "Could not unpack the update. {failed}");
    let new = program.with_file_name(".bear-torrent-update");
    let swap = || {
        // The two folders can be on different disks.
        fs::copy(folder.join(&inside), &new)?;
        fs::File::open(&new)?.sync_all()?;
        fs::rename(&new, program)
    };
    let swapped = swap();
    if swapped.is_err() {
        let _ = fs::remove_file(&new);
    }
    swapped.context("Could not replace the program.")
}

static SUCCESSOR: Mutex<Option<Successor>> = Mutex::new(None);

/// Remember what to start after the window, the list and the engine are
/// closed, or forget it.
pub fn succeed(next: Option<Successor>) {
    *SUCCESSOR.lock().unwrap() = next;
}

impl Successor {
    fn start(&self) -> std::io::Error {
        let mut command = Command::new(&self.program);
        command.args(self.args);
        // Becoming the new program releases our lock before it looks for one.
        #[cfg(unix)]
        return std::os::unix::process::CommandExt::exec(&mut command);
        // The setup waits until we are gone.
        #[cfg(not(unix))]
        match command.spawn() {
            Ok(_) => std::process::exit(0),
            Err(error) => error,
        }
    }
}

/// The last thing before the program ends.
pub fn start_successor() {
    let next = SUCCESSOR.lock().unwrap().take();
    if let Some(error) = next.map(|next| next.start()) {
        rfd::MessageDialog::new()
            .set_title("Bear Torrent")
            .set_description(format!(
                "Could not start the update ({}). Open Bear Torrent again.",
                error.kind()
            ))
            .show();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_names_are_those_of_a_release() {
        let version = Version([1, 2, 3]);
        let name = |kind: Kind| kind.file_name(version);
        assert_eq!(name(Kind::Image), "bear-torrent-1.2.3-macos.dmg");
        let setup = name(Kind::Setup);
        assert!(setup.starts_with("bear-torrent-1.2.3-windows-"));
        assert!(setup.ends_with("64-setup.exe"));
        assert!(name(Kind::Local("x".into())).ends_with("64.tar.gz"));
    }

    #[test]
    fn a_copy_that_was_not_installed_is_left_alone() {
        // The tests run from the build folder.
        assert_eq!(Kind::find(), None);
        assert_eq!(on_mac(Path::new("/tmp/bear-torrent")), None);
        let app = "/Applications/Bear Torrent.app/Contents/MacOS/bear-torrent";
        assert_eq!(on_mac(Path::new(app)), Some(Kind::Image));
    }

    #[test]
    fn the_setup_runs_only_after_closing() {
        let step = Kind::Setup.install(Version([1, 2, 3]), Path::new("s.exe"));
        let Step::Close(next) = step.unwrap() else {
            panic!("it must wait");
        };
        assert_eq!(next.program, Path::new("s.exe"));
        assert_eq!(next.args, ["/S", "/UPDATE"]);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn an_archive_replaces_the_program_or_changes_nothing() {
        let tmp = tempfile::tempdir().unwrap();
        let version = Version([1, 2, 3]);
        let program = tmp.path().join("bin/bear-torrent");
        fs::create_dir_all(program.parent().unwrap()).unwrap();
        fs::write(&program, "old").unwrap();
        let kind = Kind::Local(program.clone());
        let name = kind.file_name(version);
        let archive = tmp.path().join(&name);
        fs::write(&archive, "damaged").unwrap();
        assert!(kind.clone().install(version, &archive).is_err());
        assert_eq!(fs::read(&program).unwrap(), b"old");

        let source = tmp.path().join("source");
        let inside = source.join(name.trim_end_matches(".tar.gz"));
        fs::create_dir_all(&inside).unwrap();
        fs::write(inside.join("bear-torrent"), "new").unwrap();
        let mut tar = Command::new("tar");
        tar.arg("-C").arg(&source).arg("-czf").arg(&archive);
        assert!(tar.arg(".").status().unwrap().success());
        assert!(kind.clone().install(version, &archive).is_err());
        let mut tar = Command::new("tar");
        tar.arg("-C").arg(&source).arg("-czf").arg(&archive);
        let folder = inside.file_name().unwrap();
        assert!(tar.arg(folder).status().unwrap().success());
        let step = kind.install(version, &archive).unwrap();
        assert!(matches!(step, Step::Restart(_)));
        assert_eq!(fs::read(&program).unwrap(), b"new");
        assert_eq!(fs::read_dir(program.parent().unwrap()).unwrap().count(), 1);
    }
}
