//! Localized words and units stay on the window side of the transfer channel.

use crate::{
    theme::colors,
    transfer::{Activity, Phase, Progress, Rates},
};
use eframe::egui::{self, Ui};

impl std::fmt::Display for Rates {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let peers = if self.peers == 1 { "peer" } else { "peers" };
        write!(
            f,
            "↓ {:.2} MiB/s · ↑ {:.2} MiB/s · {} {peers}",
            self.down, self.up, self.peers
        )?;
        match &self.left {
            Some(left) => write!(f, " · {left} left"),
            None => Ok(()),
        }
    }
}

fn waiting(network: Option<&str>) -> String {
    match network {
        Some(name) => format!("Waiting for “{name}” to connect"),
        None => "Waiting for a VPN to connect".into(),
    }
}

fn preparation_text(activity: &Activity) -> String {
    match activity {
        Activity::Finding => "Looking for torrent details…".into(),
        Activity::Review => "Ready to start".into(),
        Activity::Waiting { network, .. } => waiting(network.as_deref()),
        Activity::Starting { paused: true } => "Paused".into(),
        Activity::Starting { paused: false } => "Starting".into(),
        Activity::Checking { paused: true } => "Paused · Checking files".into(),
        Activity::Checking { paused: false } => "Checking files".into(),
        _ => unreachable!("preparation stage required"),
    }
}

/// The same activity name is used for sorting, screen readers and visible text.
pub fn activity_text(p: &Progress) -> String {
    match &p.activity {
        Activity::Finding
        | Activity::Review
        | Activity::Waiting { .. }
        | Activity::Starting { .. }
        | Activity::Checking { .. } => preparation_text(&p.activity),
        Activity::Downloading => "Downloading".into(),
        Activity::Paused => "Paused".into(),
        Activity::Seeding => "Seeding".into(),
        Activity::Finishing => "Finishing".into(),
        Activity::Complete => "Download complete".into(),
        Activity::Stopped => "Stopped. Files kept on disk.".into(),
        Activity::Failed(error) => error.to_string(),
    }
}

pub fn state_color(ui: &Ui, phase: Phase) -> egui::Color32 {
    let c = colors(ui);
    match phase {
        Phase::Failed => c.fail,
        Phase::Complete => c.pass,
        Phase::Review => c.warn,
        Phase::Paused | Phase::Stopped => c.idle,
        Phase::Finding | Phase::Active => c.accent,
    }
}

/// The state in words, with the sign that goes with it.
pub(super) fn state(p: &Progress) -> String {
    let sign = match p.phase() {
        Phase::Failed => "✕ ",
        Phase::Complete => "✓ ",
        Phase::Review => "⚠ ",
        Phase::Finding => "◐ ",
        _ => "",
    };
    format!("{sign}{}", activity_text(p))
}

pub fn title(p: &Progress) -> &str {
    if p.title.is_empty() {
        "New torrent"
    } else {
        &p.title
    }
}

pub(super) fn completion(p: &Progress) -> Option<(u64, u64)> {
    let begun = !matches!(p.phase(), Phase::Finding | Phase::Review);
    (begun && p.total != 0).then_some((p.bytes, p.total))
}

/// How much is there, once something was asked for.
pub(super) fn part(p: &Progress) -> Option<f32> {
    completion(p).map(|(done, total)| done as f32 / total as f32)
}

/// Only the bar uses floating point. A single byte left must still show 99 %.
pub(super) fn percent(p: &Progress) -> String {
    let n = (100 * u128::from(p.bytes))
        .checked_div(u128::from(p.total))
        .unwrap_or_default()
        .min(100);
    format!("{n} %")
}

/// Sort by the same traffic direction that appears in the row.
pub(super) fn row_speed(p: &Progress) -> Option<f64> {
    p.rates
        .as_ref()
        .map(|rates| if p.finished { rates.up } else { rates.down })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn review_regression_percentage() {
        let mut p = Progress {
            activity: Activity::Downloading,
            ..Default::default()
        };
        assert_eq!(part(&p), None);
        assert_eq!(percent(&p), "0 %");
        p.total = 4;
        p.bytes = 1;
        assert_eq!(part(&p), Some(0.25));
        for size in [1 << 30, u64::MAX] {
            p.total = size;
            p.bytes = size - 1;
            assert_eq!(percent(&p), "99 %");
            p.bytes = size;
            assert_eq!(percent(&p), "100 %");
        }
    }

    #[test]
    fn verification_and_seeding_keep_their_own_labels() {
        let mut p = Progress {
            activity: Activity::Checking { paused: true },
            ..Default::default()
        };
        assert_eq!(state(&p), "Paused · Checking files");
        p.activity = Activity::Checking { paused: false };
        assert_eq!(state(&p), "Checking files");
        p.activity = Activity::Seeding;
        assert_eq!(state(&p), "Seeding");
        p.activity = Activity::Complete;
        assert_eq!(state(&p), "✓ Download complete");
    }

    #[test]
    fn speed_switches_direction_for_finished_downloads() {
        let rates = Rates {
            down: 2.25,
            up: 1.5,
            peers: 1,
            left: Some("2s".into()),
        };
        assert_eq!(
            rates.to_string(),
            "↓ 2.25 MiB/s · ↑ 1.50 MiB/s · 1 peer · 2s left"
        );
        let mut p = Progress {
            rates: Some(rates),
            ..Default::default()
        };
        assert_eq!(row_speed(&p), Some(2.25));
        p.finished = true;
        assert_eq!(row_speed(&p), Some(1.5));
    }
}
