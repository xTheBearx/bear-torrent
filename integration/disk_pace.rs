//! Runs the tests of one engine patch. The engine is not a workspace member, so
//! its own test run cannot reach them.

#[path = "../vendor/librqbit/src/torrent_state/live/disk_pace.rs"]
mod disk_pace;
