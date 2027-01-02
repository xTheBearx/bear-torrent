//! Exercise desktop commands and rendering with temporary storage.

use super::*;

pub(super) fn client(store: Option<Store>, links: &[&str]) -> Client {
    let engine = Engine::new(Limits::default(), Choice::Any, true);
    let links = links.iter().map(|l| l.to_string()).collect();
    Client::new(engine, store, links, mpsc::channel().1)
}

pub(super) fn draw(client: &mut Client) {
    let ctx = egui::Context::default();
    install(&ctx);
    let mut output = ctx.run_ui(Default::default(), |ui| client.window(ui));
    output.textures_delta.clear();
    assert!(!output.shapes.is_empty());
}

#[tokio::test]
async fn missing_store_warning_survives_navigation() {
    let mut c = client(None, &[]);
    assert!(c.list_warning().is_some());
    c.page = Page::List;
    draw(&mut c);
    assert!(c.list_warning().is_some());
}

#[tokio::test]
async fn closing_asks_only_during_a_download() {
    let mut client = client(None, &[]);
    assert!(client.may_close());
    for (phase, finished, asks) in [
        (Phase::Finding, false, false),
        (Phase::Review, false, false),
        (Phase::Active, false, true),
        (Phase::Paused, false, false), // It stays paused after a restart.
        (Phase::Active, true, false),  // Seeding
        (Phase::Complete, true, false),
        (Phase::Failed, false, false),
    ] {
        client.items = vec![
            Item::fake(1, Phase::Complete, true),
            Item::fake(2, phase, finished),
        ];
        client.closing = Closing::No;
        assert_eq!(client.may_close(), !asks, "{phase:?}");
        // Asking a second time closes.
        assert!(client.may_close());
    }
}

#[tokio::test]
async fn opening_a_link_requires_confirmation() {
    let mut client = client(None, &["magnet:?xt=a", "", "b.torrent"]);
    draw(&mut client);
    assert!(client.items.is_empty());
    assert_eq!((client.page, &*client.source), (Page::Add, "magnet:?xt=a"));
    // Another link waits its turn.
    client.open(vec!["c.torrent".into()]);
    assert_eq!(client.source, "magnet:?xt=a");
    assert_eq!(client.waiting, ["b.torrent", "c.torrent"]);
    client.next_link();
    assert_eq!(client.source, "b.torrent");
    // An empty one only shows the window.
    client.source.clear();
    client.waiting.clear();
    client.page = Page::List;
    client.open(vec![]);
    assert_eq!(client.page, Page::List);
}

#[tokio::test]
async fn every_page_and_state_can_be_shown() {
    let mut client = client(None, &[]);
    assert!(eframe::App::reuse_pointer_frames(&client));
    use Phase::*;
    let phases = [Finding, Review, Active, Paused, Complete, Stopped, Failed];
    for (id, phase) in (1..).zip(phases) {
        client.items.push(Item::fake(id, phase, false));
    }
    let items = (1..=7).map(Page::Item);
    for page in [Page::List, Page::Add].into_iter().chain(items) {
        client.page = page;
        draw(&mut client);
        assert_eq!(client.page, page);
    }
    use settings::Page::{DefaultApp, Look, Network, Speed};
    let pages = [Network, Speed, DefaultApp, Look]
        .map(|page| Command::System(SystemAction::Settings(page)));
    for command in pages.into_iter().chain([
        Command::System(SystemAction::Help),
        Command::System(SystemAction::About),
    ]) {
        client.run(command, &egui::Context::default());
        draw(&mut client);
        assert!(!matches!(client.dialog, Dialog::None));
    }
    client.dialog = Dialog::None;
    client.page = Page::Item(99);
    draw(&mut client);
    assert_eq!(client.page, Page::List);
}

#[tokio::test]
async fn the_same_torrent_is_not_added_twice() {
    let dir = tempfile::tempdir().unwrap();
    let mut client = client(Some(Store::new(dir.path().into()).unwrap()), &[]);
    client.items = vec![Item::fake(1, Phase::Active, false)];
    client.update(false);
    let mut again = Item::fake(1, Phase::Review, false);
    again.id = 2;
    client.items.push(again);
    client.page = Page::Item(2);
    client.update(false);
    assert_eq!((client.items.len(), client.page), (1, Page::Item(1)));
    assert!(client.notice.contains("already"));
    // The first one is still saved.
    assert_eq!(client.store.as_ref().unwrap().load().len(), 1);
    client.act(1, Ask::Remove, &egui::Context::default());
    assert!(
        client.items.is_empty()
            && client.store.as_ref().unwrap().load().is_empty()
    );
    assert_eq!(client.page, Page::List);
}

#[tokio::test]
async fn forward_returns_to_the_page_that_back_left() {
    use super::commands::Command;
    let ctx = egui::Context::default();
    let mut client = client(None, &[]);
    assert!(client.can(Command::Forward).is_err());
    client.run(Command::Back, &ctx);
    assert_eq!(client.page, Page::List);
    client.run(Command::Forward, &ctx);
    assert_eq!(client.page, Page::Add);
}
