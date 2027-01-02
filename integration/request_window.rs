//! Runs the tests of one engine patch. The engine is not a workspace member, so
//! its own test run cannot reach them.

#[path = "../vendor/librqbit/src/torrent_state/live/request_window.rs"]
mod request_window;

// Uses what the engine uses, so nothing is reported as unused here.
#[test]
fn a_new_window_never_exceeds_the_engine_limit() {
    let window =
        request_window::RequestWindow::new(16, std::time::Instant::now());
    assert_eq!(window.size(), 16);
}
