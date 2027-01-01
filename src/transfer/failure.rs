//! Classify the error before building a message. In particular, the OS may
//! translate I/O error messages even when the application is using English.

use super::preparation::FilesMissing;
use crate::safety;
use std::{fmt, io};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    DiskFull,
    Io(io::ErrorKind, String),
    Blocked(String),
    FilesMissing,
    WorkerStopped,
    Other(String),
}

impl Failure {
    pub(super) fn classify(error: &anyhow::Error) -> Self {
        if let Some(own) = Self::by_type(error) {
            return own;
        }
        let message = || {
            let details = format!("{error:#}");
            safety::clean(
                details.split("Stack backtrace:").next().unwrap_or_default(),
            )
        };
        for cause in error.chain() {
            if let Some(err) = cause.downcast_ref::<io::Error>() {
                return match err.kind() {
                    io::ErrorKind::StorageFull => Self::DiskFull,
                    kind => Self::Io(kind, message()),
                };
            }
        }
        let detail = message();
        if error.is::<safety::Blocked>() {
            Self::Blocked(detail)
        } else if error.is::<EngineMessage>()
            && Self::reported_full(&error.to_string())
        {
            Self::DiskFull
        } else {
            Self::Other(detail)
        }
    }

    /// Failures that need no message from their cause.
    fn by_type(error: &anyhow::Error) -> Option<Self> {
        if error.is::<tokio::task::JoinError>() {
            Some(Self::WorkerStopped)
        } else if error.is::<FilesMissing>() {
            Some(Self::FilesMissing)
        } else {
            None
        }
    }

    // librqbit's TorrentStats::error is already a string. Keep this fallback
    // confined to that boundary. A local path or a context line is not an
    // errno.
    fn reported_full(message: &str) -> bool {
        message.lines().any(|line| {
            let line = line.trim_end();
            line.ends_with("No space left on device")
                || (cfg!(unix) && line.ends_with("(os error 28)"))
                || (cfg!(windows) && line.ends_with("(os error 112)"))
        })
    }

    /// The diagnostic log must never include filenames or strings from a peer.
    pub(super) fn category(&self) -> String {
        match self {
            Self::DiskFull => "disk full".into(),
            Self::Io(kind, _) => format!("I/O error ({kind:?})"),
            Self::Blocked(_) => "blocked by a file safety check".into(),
            Self::FilesMissing => "saved files are missing".into(),
            Self::WorkerStopped => "worker stopped unexpectedly".into(),
            Self::Other(_) => "transfer failed".into(),
        }
    }
}

/// An untyped message reported by the engine's status API.
#[derive(Debug)]
pub(super) struct EngineMessage(pub String);

impl fmt::Display for EngineMessage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for EngineMessage {}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DiskFull => f.write_str(
                "The disk is full. Free some space, then try again.",
            ),
            Self::Blocked(reason) => f.write_str(reason),
            Self::FilesMissing => FilesMissing.fmt(f),
            Self::WorkerStopped => f.write_str(
                "The torrent engine stopped unexpectedly. Try again.",
            ),
            Self::Io(_, reason) | Self::Other(reason) => {
                write!(f, "Transfer failed: {reason}")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_errors_survive_context_and_translation() {
        let io =
            io::Error::new(io::ErrorKind::StorageFull, "Espace insuffisant");
        let full =
            anyhow::Error::new(io).context("Could not save /private/download");
        assert_eq!(Failure::classify(&full), Failure::DiskFull);

        let io = io::Error::from(io::ErrorKind::PermissionDenied);
        let denied = anyhow::Error::new(io).context("No space left on device");
        let failure = Failure::classify(&denied);
        assert!(matches!(
            failure,
            Failure::Io(io::ErrorKind::PermissionDenied, _)
        ));
        assert!(!failure.category().contains("No space"));
        let text = anyhow::anyhow!("private name (os error 28)");
        let other = Failure::classify(&text);
        assert!(matches!(other, Failure::Other(_)));
        assert!(!other.category().contains("private"));
    }

    #[test]
    fn engine_messages_are_one_readable_line() {
        let code = if cfg!(windows) { 112 } else { 28 };
        let raw = format!(
            "error writing to file 0\n\nCaused by:\n    No space left on \
             device (os error {code})\n\nStack backtrace:\n   0: foo"
        );
        let error = anyhow::Error::new(EngineMessage(raw));
        assert_eq!(Failure::classify(&error), Failure::DiskFull);
        let error = anyhow::anyhow!(
            "bad\n\nCaused by:\n    reason\n\nStack backtrace:\n   0: foo"
        );
        assert_eq!(
            Failure::classify(&error).to_string(),
            "Transfer failed: bad Caused by: reason"
        );
        let blocked = anyhow::Error::new(safety::Blocked("example".into()))
            .context("review");
        let text_only = anyhow::anyhow!("Blocked for safety: example");
        assert!(matches!(Failure::classify(&text_only), Failure::Other(_)));
        assert!(matches!(Failure::classify(&blocked), Failure::Blocked(_)));
    }
}
