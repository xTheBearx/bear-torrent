//! Build and publisher details shared by About and Updates.

use super::*;
use crate::update::Version;
use crate::widgets::open_page;
use aws_lc_rs::digest::{digest, SHA256};

pub(super) fn build() -> String {
    let arch = std::env::consts::ARCH;
    format!("Bear Torrent {} ({arch})", Version::current())
}

pub(super) fn notes(version: Version) -> String {
    format!("https://github.com/xTheBearx/bear-torrent/releases/tag/v{version}")
}

fn fingerprint() -> String {
    use std::fmt::Write;
    let certificate = include_bytes!("../../packaging/Bear-Windows.cer");
    let mut hex = String::with_capacity(64);
    for byte in digest(&SHA256, certificate).as_ref() {
        write!(hex, "{byte:02X}").expect("writing to a String");
    }
    hex
}

pub(super) fn details(ui: &mut egui::Ui) {
    ui.collapsing("Signing details", |ui| {
        ui.label("Expected publisher for updates and Windows installers");
        ui.label(bold("xTheBearx", BODY));
        ui.label("Certificate fingerprint (SHA-256)");
        let hex = fingerprint();
        let (first, last) = hex.split_at(32);
        ui.monospace(format!("{first}\n{last}"));
        if button(ui, true, "Copy fingerprint").clicked() {
            ui.ctx().copy_text(hex);
        }
    });
}

pub(super) fn release_notes(ui: &mut egui::Ui) {
    let key = ui.scope_id().with("notes unavailable");
    if button(ui, true, "Release notes")
        .on_hover_text("Open this release on GitHub in your browser")
        .clicked()
    {
        let failed = !open_page(&notes(Version::current()));
        ui.data_mut(|data| data.insert_temp(key, failed));
    }
    if ui.data(|data| data.get_temp(key)).unwrap_or(false) {
        ui.label("Could not open your browser. Copy this address instead.");
        ui.add(egui::Label::new(notes(Version::current())).selectable(true));
    }
}

#[test]
fn about_identifies_this_build_and_the_expected_release_certificate() {
    let version = env!("CARGO_PKG_VERSION");
    let arch = std::env::consts::ARCH;
    assert_eq!(build(), format!("Bear Torrent {version} ({arch})"));
    let releases = "https://github.com/xTheBearx/bear-torrent/releases";
    assert_eq!(
        notes(Version::current()),
        format!("{releases}/tag/v{version}")
    );
    let expected = "160C2F72951DE003913995F9FFCA7205\
                    4886BE70D5067376BACDC0DE1D62304A";
    assert_eq!(fingerprint(), expected);
}
