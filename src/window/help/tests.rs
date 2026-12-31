//! The help view and its list of keys.

use super::*;
use crate::window::commands::{Command, SystemAction};
use eframe::egui::Modifiers;

fn written(shortcut: egui::KeyboardShortcut) -> String {
    let key = match shortcut.logical_key.name() {
        "Plus" => "+",
        "Minus" => "-",
        "Comma" => ",",
        other => other,
    };
    let held = shortcut.modifiers;
    let ctrl = if held.matches_logically(Modifiers::COMMAND) {
        "Ctrl+"
    } else if held.alt {
        "Alt+"
    } else {
        ""
    };
    format!("{ctrl}{key}")
}

/// The list of keys is written by hand, so it is held to the program's.
#[test]
fn every_key_is_in_the_help() {
    let all = help::topics(help::TEXT);
    let keys = all.last().unwrap();
    for command in Command::all() {
        let Some(shortcut) = command.keys() else {
            continue;
        };
        let key = written(shortcut);
        let key = key.replace("ArrowLeft", "Left");
        let key = key.replace("ArrowRight", "Right");
        let key = key.replace("Num", "");
        assert!(keys.has(&key), "{command:?} {key}");
    }
}

#[tokio::test]
async fn f1_shows_the_first_topic_and_the_view_keeps_its_place() {
    let ctx = egui::Context::default();
    let mut client = crate::window::tests::client(None, &[]);
    client.help.topic = 3;
    client.run(Command::Help, &ctx);
    assert_eq!((client.page, client.help.topic), (Page::Help, 3));
    client.run(Command::Back, &ctx);
    client.run(Command::System(SystemAction::Help), &ctx);
    assert_eq!((client.page, client.help.topic), (Page::Help, 0));
}

#[tokio::test]
async fn the_view_shows_in_a_wide_and_a_narrow_window() {
    let mut client = crate::window::tests::client(None, &[]);
    client.page = Page::Help;
    for wide in [860., 460.] {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let size = egui::vec2(wide, 400.);
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                Default::default(),
                size,
            )),
            ..Default::default()
        };
        ctx.run_ui(input, |ui| client.window(ui))
            .drop_without_applying_deltas();
    }
}

/// Ctrl and the wheel over the text leave the rest of the window as it is.
#[tokio::test]
async fn zooming_over_the_text_enlarges_only_the_text() {
    let mut client = crate::window::tests::client(None, &[]);
    client.page = Page::Help;
    let ctx = egui::Context::default();
    crate::theme::install(&ctx);
    let over = egui::pos2(600., 200.);
    let size = egui::vec2(860., 400.);
    for events in [
        vec![egui::Event::PointerMoved(over)],
        vec![egui::Event::Zoom(1.5)],
    ] {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                Default::default(),
                size,
            )),
            events,
            ..Default::default()
        };
        ctx.run_ui(input, |ui| client.window(ui))
            .drop_without_applying_deltas();
    }
    assert_eq!(ctx.zoom_factor(), 1.);
    assert!(client.help.zoom(&ctx, 1.));
}
