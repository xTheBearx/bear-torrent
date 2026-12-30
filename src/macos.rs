//! AppKit sends files and links to the running app through its delegate.
//! winit owns that delegate and checks its identity on every event-loop turn.

use eframe::egui;
use std::sync::{mpsc, OnceLock};

static UI: OnceLock<egui::Context> = OnceLock::new();

pub fn ready(ctx: &egui::Context) {
    let _ = UI.set(ctx.clone());
}

/// The first frame drains cold-launch requests. Later deliveries must wake
/// the UI even if its window is minimized.
pub fn handoff(sender: mpsc::Sender<Vec<String>>) -> impl Fn(Vec<String>) {
    move |links| {
        if sender.send(links).is_ok() {
            if let Some(ctx) = UI.get() {
                ctx.request_repaint();
            }
        }
    }
}

#[cfg(target_os = "macos")]
pub use cocoa::on_open;

#[cfg(target_os = "macos")]
mod cocoa {
    use super::OnceLock;
    use objc2::{
        ffi,
        runtime::{AnyObject, Imp, Sel},
        sel, MainThreadMarker,
    };
    use objc2_app_kit::NSApplication;
    use objc2_foundation::{NSArray, NSURL};

    type Open = Box<dyn Fn(Vec<String>) + Send + Sync>;
    static OPEN: OnceLock<Open> = OnceLock::new();

    type OpenUrls =
        extern "C-unwind" fn(&AnyObject, Sel, &NSApplication, &NSArray<NSURL>);

    extern "C-unwind" fn open_urls(
        _: &AnyObject,
        _: Sel,
        _: &NSApplication,
        urls: &NSArray<NSURL>,
    ) {
        if let Some(open) = OPEN.get() {
            let links = (0..urls.count())
                .filter_map(|i| urls.objectAtIndex(i).absoluteString());
            open(links.map(|link| link.to_string()).collect());
        }
    }

    /// Call after making the event loop, before launch URLs arrive. Add just
    /// the optional selector to winit's existing class. Never replace a method
    /// it owns.
    pub fn on_open(
        open: impl Fn(Vec<String>) + Send + Sync + 'static,
    ) -> Result<(), &'static str> {
        let main = MainThreadMarker::new()
            .ok_or("The app must start on the main thread")?;
        let app = NSApplication::sharedApplication(main);
        let delegate = app.delegate().ok_or("No application delegate")?;
        let object: &AnyObject = (*delegate).as_ref();
        let class = object.class();
        let selector = sel!(application:openURLs:);
        if class.instance_method(selector).is_some() {
            return Err("The application delegate already handles URLs");
        }
        OPEN.set(Box::new(open))
            .map_err(|_| "Already handling URLs")?;
        add_url_handler(class, selector)
    }

    fn add_url_handler(
        class: &objc2::runtime::AnyClass,
        selector: Sel,
    ) -> Result<(), &'static str> {
        // SAFETY: AppKit's application:openURLs: returns void and passes the
        // receiver, selector, application and NSArray<NSURL> (v@:@@). An IMP
        // erases these types. The callback uses no delegate-specific fields.
        let added = unsafe {
            let method = std::mem::transmute::<OpenUrls, Imp>(open_urls);
            ffi::class_addMethod(
                std::ptr::from_ref(class).cast_mut(),
                selector,
                method,
                c"v@:@@".as_ptr(),
            )
        };
        if !added.as_bool() {
            return Err("Could not register the URL handler");
        }
        Ok(())
    }
}
