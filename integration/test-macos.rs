//! Run on the main thread with `cargo test --test macos-open`. Exercise
//! the real AppKit delegate without opening a browser or starting a transfer.

#[path = "../src/macos.rs"]
mod macos;

const MAGNET: &str =
    "magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567";
const FILE: &str = "file:///tmp/Bear%20Torrent.torrent";

fn main() {
    let (send, received) = std::sync::mpsc::channel();
    let context = eframe::egui::Context::default();
    let (wake, requests) = std::sync::mpsc::channel();
    context.set_repaint_observer(move |info| {
        let _ = wake.send(info.delay);
    });
    exercise(macos::handoff(send), &context);
    assert_eq!(received.try_recv().unwrap(), [MAGNET]);
    assert_eq!(received.try_recv().unwrap(), [FILE]);
    assert!(received.try_recv().is_err());
    assert_eq!(requests.try_recv().unwrap(), std::time::Duration::ZERO);
    assert!(requests.try_recv().is_err());
}

// The same queue and wakeup can be checked without AppKit on other systems.
#[cfg(not(target_os = "macos"))]
fn exercise(open: impl Fn(Vec<String>), ctx: &eframe::egui::Context) {
    open(vec![MAGNET.into()]);
    macos::ready(ctx);
    open(vec![FILE.into()]);
}

#[cfg(target_os = "macos")]
use launch::exercise;

#[cfg(target_os = "macos")]
mod launch {
    use super::{macos, FILE, MAGNET};
    use objc2::{msg_send, MainThreadMarker};
    use objc2_app_kit::NSApplication;
    use objc2_foundation::{NSArray, NSString, NSURL};
    use winit::{
        application::ApplicationHandler,
        event::WindowEvent,
        event_loop::{ActiveEventLoop, EventLoop},
        window::WindowId,
    };

    fn deliver(link: &str) {
        let app =
            NSApplication::sharedApplication(MainThreadMarker::new().unwrap());
        let delegate = app.delegate().unwrap();
        let url = NSURL::URLWithString(&NSString::from_str(link)).unwrap();
        let urls = NSArray::from_retained_slice(&[url]);
        // SAFETY: on_open registered this selector on the application delegate.
        unsafe {
            let _: () =
                msg_send![&*delegate, application: &*app, openURLs: &*urls];
        }
    }

    struct Launch;
    impl ApplicationHandler for Launch {
        fn resumed(&mut self, _: &ActiveEventLoop) {
            deliver(FILE);
        }

        fn window_event(
            &mut self,
            _: &ActiveEventLoop,
            _: WindowId,
            _: WindowEvent,
        ) {
        }

        fn about_to_wait(&mut self, events: &ActiveEventLoop) {
            // This observer looks up winit's original delegate on the app.
            events.exit();
        }
    }

    pub(super) fn exercise(
        open: impl Fn(Vec<String>) + Send + Sync + 'static,
        ctx: &eframe::egui::Context,
    ) {
        let events = EventLoop::new().unwrap();
        let app =
            NSApplication::sharedApplication(MainThreadMarker::new().unwrap());
        let original = app.delegate().unwrap();
        macos::on_open(open).unwrap();
        assert!(std::ptr::eq(&*original, &*app.delegate().unwrap()));
        deliver(MAGNET);
        macos::ready(ctx);
        events.run_app(&mut Launch).unwrap();
    }
}
