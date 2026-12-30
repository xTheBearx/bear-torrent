//! Tells the user how a download ended while they are doing something else.

use crate::transfer::News;

/// Set up for this app by the Windows installers. Without it Windows shows
/// nothing.
#[cfg(windows)]
const APP_ID: &str = "BearTorrent";

/// Linux desktops read the text as markup, and a torrent's name could contain
/// some.
#[cfg(target_os = "linux")]
fn plain(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Show a desktop notification. Systems without them are left alone.
pub fn show(news: News) {
    let (title, name) = match news {
        News::Finished(name) => ("Download complete", name),
        News::Failed(name) => ("Download failed", name),
    };
    // The desktop can take a while to answer.
    std::thread::spawn(move || {
        #[cfg(target_os = "linux")]
        let _ = crate::dbus::notify(title, &plain(&name), "bear-torrent");
        #[cfg(not(target_os = "linux"))]
        {
            let mut note = notify_rust::Notification::new();
            note.appname("Bear Torrent").summary(title).body(&name);
            #[cfg(windows)]
            note.app_id(APP_ID);
            // Without this macOS says that another app sent it.
            #[cfg(target_os = "macos")]
            let _ = notify_rust::set_application(
                "io.github.xthebearx.bear-torrent",
            );
            let _ = note.show();
        }
    });
}

#[cfg(target_os = "linux")]
#[test]
fn names_cannot_add_markup() {
    assert_eq!(
        plain("<a href=\"x\">R&B</a>"),
        "&lt;a href=\"x\"&gt;R&amp;B&lt;/a&gt;"
    );
}
