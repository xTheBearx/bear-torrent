//! Small questions to the system: the Downloads folder and the free space on a
//! disk.

use std::path::{Path, PathBuf};

/// The user's Downloads folder, or else their home folder.
pub fn downloads() -> Option<PathBuf> {
    let home = std::env::home_dir().filter(|p| p.is_absolute());
    named_downloads(home.as_deref()).or(home)
}

#[cfg(windows)]
fn named_downloads(_: Option<&Path>) -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::{
        System::Com::CoTaskMemFree,
        UI::Shell::{FOLDERID_Downloads, SHGetKnownFolderPath},
    };
    let mut text = std::ptr::null_mut::<u16>();
    // SAFETY: on success `text` is a string that ends in 0. It is freed either
    // way, as Windows asks.
    unsafe {
        let result = SHGetKnownFolderPath(
            &FOLDERID_Downloads,
            0,
            std::ptr::null_mut(),
            &mut text,
        );
        let path = (result == 0 && !text.is_null()).then(|| {
            let len = (0..).take_while(|i| *text.add(*i) != 0).count();
            std::ffi::OsString::from_wide(std::slice::from_raw_parts(text, len))
                .into()
        });
        CoTaskMemFree(text.cast());
        path
    }
}

#[cfg(target_os = "macos")]
fn named_downloads(home: Option<&Path>) -> Option<PathBuf> {
    Some(home?.join("Downloads"))
}

/// Desktops keep its name, which is often translated, in a small shell script.
#[cfg(not(any(windows, target_os = "macos")))]
fn named_downloads(home: Option<&Path>) -> Option<PathBuf> {
    let home = home?;
    let config = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from);
    let config = config.filter(|p| p.is_absolute());
    let config = config.unwrap_or_else(|| home.join(".config"));
    let text = std::fs::read_to_string(config.join("user-dirs.dirs")).ok()?;
    from_user_dirs(&text, home)
}

#[cfg(not(any(windows, target_os = "macos")))]
fn from_user_dirs(text: &str, home: &Path) -> Option<PathBuf> {
    let line = |line: &str| {
        let (name, value) = line.split_once('=')?;
        let value = value.trim().strip_prefix('"')?.strip_suffix('"')?;
        (name.trim() == "XDG_DOWNLOAD_DIR").then(|| value.to_owned())
    };
    let value = text.lines().rev().find_map(line)?;
    // A backslash keeps the next character as it is.
    let mut plain = String::new();
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        plain.extend(if c == '\\' { chars.next() } else { Some(c) });
    }
    match plain.strip_prefix("$HOME/") {
        // The home folder itself means that there is none.
        Some("") => None,
        Some(rest) => Some(home.join(rest)),
        None => Some(PathBuf::from(plain)).filter(|p| p.is_absolute()),
    }
}

/// The bytes that this user can still write to the disk that holds the folder.
#[cfg(unix)]
pub fn free_space(folder: &Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt;
    let path = std::ffi::CString::new(folder.as_os_str().as_bytes()).ok()?;
    let mut disk = std::mem::MaybeUninit::<libc::statvfs>::uninit();
    // SAFETY: the path ends in 0, and `disk` is only read once the call has
    // filled it.
    let disk = unsafe {
        if libc::statvfs(path.as_ptr(), disk.as_mut_ptr()) != 0 {
            return None;
        }
        disk.assume_init()
    };
    // The types differ between systems.
    #[allow(clippy::unnecessary_cast)]
    (disk.f_bavail as u64).checked_mul(disk.f_frsize as u64)
}

#[cfg(windows)]
pub fn free_space(folder: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let path: Vec<u16> = folder.as_os_str().encode_wide().chain([0]).collect();
    let mut free = 0;
    let none = std::ptr::null_mut();
    // SAFETY: the path ends in 0, and Windows allows leaving out the other two
    // results.
    let ok =
        unsafe { GetDiskFreeSpaceExW(path.as_ptr(), &mut free, none, none) };
    (ok != 0).then_some(free)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_disk_and_the_folder_are_found() {
        let dir = tempfile::tempdir().unwrap();
        assert!(free_space(dir.path()).unwrap() > 0);
        assert_eq!(free_space(&dir.path().join("missing")), None);
        assert!(downloads().unwrap().is_absolute());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_downloads_folder_is_read_as_desktops_write_it() {
        let read = |value: &str| {
            let text = format!(
                "# note\nXDG_MUSIC_DIR=\"$HOME/M\"\nXDG_DOWNLOAD_DIR={value}\n"
            );
            from_user_dirs(&text, Path::new("/home/me"))
        };
        assert_eq!(
            read("\"$HOME/Téléchargements\"").unwrap(),
            Path::new("/home/me/Téléchargements")
        );
        assert_eq!(
            read(r#""/data/a \"b\" \$c""#).unwrap(),
            Path::new("/data/a \"b\" $c")
        );
        for bad in ["\"$HOME/\"", "\"relative\"", "/unquoted", "\"", "\"\"", ""]
        {
            assert_eq!(read(bad), None, "{bad}");
        }
        assert_eq!(
            from_user_dirs("XDG_MUSIC_DIR=\"/m\"", Path::new("/")),
            None
        );
    }
}
