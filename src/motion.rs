//! Whether the system asks for less motion. Asked in the background, at the
//! start and each time the window is come back to.

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

static LESS: AtomicBool = AtomicBool::new(false);

/// What the system said last. No until it has answered.
pub fn less() -> bool {
    LESS.load(Relaxed)
}

/// Ask again. A system that does not say leaves motion on.
pub fn look() {
    let _ = std::thread::Builder::new()
        .name("motion".into())
        .spawn(|| LESS.store(asked(), Relaxed));
}

/// "Animation effects" in the settings of Windows.
#[cfg(windows)]
fn asked() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION,
    };
    let mut animates: i32 = 1;
    // SAFETY: for this question Windows writes one BOOL to the pointer.
    let answered = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            (&raw mut animates).cast(),
            0,
        )
    };
    answered != 0 && animates == 0
}

/// "Reduce motion" in the settings of macOS.
#[cfg(target_os = "macos")]
fn asked() -> bool {
    objc2_app_kit::NSWorkspace::sharedWorkspace()
        .accessibilityDisplayShouldReduceMotion()
}

/// GNOME and its relatives have one switch for animations, KDE a speed where
/// none is zero.
#[cfg(not(any(windows, target_os = "macos")))]
fn asked() -> bool {
    gnome().is_some_and(|said| off_in_gnome(&said))
        || kde().is_some_and(|text| off_in_kde(&text))
}

#[cfg(not(any(windows, target_os = "macos")))]
fn gnome() -> Option<String> {
    let asked = std::process::Command::new("gsettings")
        .args(["get", "org.gnome.desktop.interface", "enable-animations"])
        .output()
        .ok()?;
    String::from_utf8(asked.stdout).ok()
}

#[cfg(not(any(windows, target_os = "macos")))]
fn kde() -> Option<String> {
    let set = std::env::var_os("XDG_CONFIG_HOME").map(std::path::PathBuf::from);
    let set = set.filter(|path| path.is_absolute());
    let folder = match set {
        Some(folder) => folder,
        None => std::env::home_dir()?.join(".config"),
    };
    std::fs::read_to_string(folder.join("kdeglobals")).ok()
}

#[cfg(not(any(windows, target_os = "macos")))]
fn off_in_gnome(said: &str) -> bool {
    said.trim() == "false"
}

#[cfg(not(any(windows, target_os = "macos")))]
fn off_in_kde(text: &str) -> bool {
    text.lines().any(|line| {
        line.split_once('=').is_some_and(|(name, value)| {
            name.trim() == "AnimationDurationFactor"
                && value.trim().parse() == Ok(0.0_f32)
        })
    })
}

#[cfg(all(test, not(any(windows, target_os = "macos"))))]
mod tests {
    use super::*;

    #[test]
    fn only_a_clear_no_stops_motion() {
        assert!(off_in_gnome("false\n"));
        assert!(!off_in_gnome("true\n") && !off_in_gnome(""));
        assert!(off_in_kde("[KDE]\nAnimationDurationFactor=0\n"));
        assert!(!off_in_kde("[KDE]\nAnimationDurationFactor=0.5\n"));
        assert!(!off_in_kde(""));
    }
}
