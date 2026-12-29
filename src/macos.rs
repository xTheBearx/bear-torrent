//! macOS sends links and files to the running app instead of starting it with them.

use objc2::{
    define_class, msg_send, rc::Retained, runtime::ProtocolObject, MainThreadMarker, MainThreadOnly,
};
use objc2_app_kit::{NSApplication, NSApplicationDelegate};
use objc2_foundation::{NSArray, NSObject, NSObjectProtocol, NSURL};
use std::sync::OnceLock;

type Open = Box<dyn Fn(Vec<String>) + Send + Sync>;
static OPEN: OnceLock<Open> = OnceLock::new();

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "BearTorrentDelegate"]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl NSApplicationDelegate for Delegate {
        #[unsafe(method(application:openURLs:))]
        fn open_urls(&self, _app: &NSApplication, urls: &NSArray<NSURL>) {
            let links = urls.iter().filter_map(|url| url.absoluteString());
            if let Some(open) = OPEN.get() {
                open(links.map(|link| link.to_string()).collect());
            }
        }
    }
);

/// Call after making the event loop and before running it. Links that started the app
/// arrive first.
pub fn on_open(open: impl Fn(Vec<String>) + Send + Sync + 'static) {
    let main = MainThreadMarker::new().expect("Called from the main thread");
    let _ = OPEN.set(Box::new(open));
    let delegate: Retained<Delegate> = unsafe { msg_send![Delegate::alloc(main), init] };
    NSApplication::sharedApplication(main).setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    // The app does not keep it alive.
    std::mem::forget(delegate);
}
