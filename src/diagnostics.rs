//! Bounded, best-effort local diagnostics. Only record operation names,
//! categories and error codes. Links, paths, peer addresses and raw engine
//! messages stay out.

use std::{
    fmt::Display,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{mpsc, OnceLock},
    time::{SystemTime, UNIX_EPOCH},
};

static EVENTS: OnceLock<mpsc::SyncSender<String>> = OnceLock::new();
static FOLDER: OnceLock<PathBuf> = OnceLock::new();
const MAX_BYTES: u64 = 256 * 1024;

pub fn start(directory: PathBuf) {
    let _ = FOLDER.set(directory.clone());
    let (sender, events) = mpsc::sync_channel::<String>(128);
    let worker = std::thread::Builder::new()
        .name("diagnostics".into())
        .spawn(move || {
            for event in events {
                // A full or disconnected disk can also be what we are
                // reporting.
                let _ = append(&directory, &event, MAX_BYTES);
            }
        });
    if worker.is_ok() {
        let _ = EVENTS.set(sender);
    }
}

pub fn error(operation: &'static str, error: &anyhow::Error) {
    record(operation, error_category(error));
}

fn error_category(error: &anyhow::Error) -> String {
    if let Some(io) = error.downcast_ref::<io::Error>() {
        io.kind().to_string()
    } else if let Some(json) = error.downcast_ref::<serde_json::Error>() {
        format!("invalid JSON at line {}", json.line())
    } else {
        "invalid or unavailable data".into()
    }
}

pub fn record(operation: &'static str, reason: impl Display) {
    if let Some(events) = EVENTS.get() {
        let _ = events.try_send(entry(operation, reason));
    }
}

fn entry(operation: &'static str, reason: impl Display) -> String {
    let time = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let reason: String = reason
        .to_string()
        .chars()
        .filter(|c| !c.is_control())
        .take(160)
        .collect();
    format!("{time}  {operation}  {reason}")
}

/// Writes down where the program failed, should it ever stop on its own. Only
/// the place in the source: a message can name a file.
pub fn watch_for_panics() {
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let place = info.location().map(ToString::to_string);
        if let Some(folder) = FOLDER.get() {
            let line = entry("stopped", place.unwrap_or_default());
            let _ = append(folder, &line, MAX_BYTES);
        }
        usual(info);
    }));
}

fn append(directory: &Path, line: &str, limit: u64) -> io::Result<()> {
    let path = directory.join("diagnostics.log");
    if let Ok(info) = path.symlink_metadata() {
        if !info.is_file() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        if info.len() + line.len() as u64 + 1 > limit {
            let old = directory.join("diagnostics.old.log");
            match fs::remove_file(&old) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
            fs::rename(&path, old)?;
        }
    }
    let mut options = fs::OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600).custom_flags(libc::O_NOFOLLOW);
    }
    writeln!(options.open(path)?, "{line}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn categories_exclude_paths_links_and_raw_errors() {
        let io =
            io::Error::new(io::ErrorKind::PermissionDenied, "private-file.iso");
        let error = anyhow::Error::new(io).context("/home/private");
        assert_eq!(
            error_category(&error),
            io::ErrorKind::PermissionDenied.to_string()
        );
        let json =
            serde_json::from_str::<u32>(r#""private-file.iso""#).unwrap_err();
        assert_eq!(error_category(&json.into()), "invalid JSON at line 1");
        let other = anyhow::anyhow!("magnet:?xt=private 192.0.2.1");
        assert_eq!(error_category(&other), "invalid or unavailable data");
    }

    #[test]
    fn only_the_current_and_previous_log_are_kept() {
        let dir = tempfile::tempdir().unwrap();
        for word in ["first", "second", "third"] {
            append(dir.path(), word, 8).unwrap();
        }
        assert_eq!(
            fs::read_to_string(dir.path().join("diagnostics.old.log")).unwrap(),
            "second\n"
        );
        assert_eq!(
            fs::read_to_string(dir.path().join("diagnostics.log")).unwrap(),
            "third\n"
        );
        assert_eq!(dir.path().read_dir().unwrap().count(), 2);
    }
}
