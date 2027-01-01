//! Embed the Bear Torrent icon in Windows executables.

fn main() {
    println!("cargo:rerun-if-changed=packaging/bear-torrent.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        winresource::WindowsResource::new()
            .set_icon("packaging/bear-torrent.ico")
            .compile()
            .expect("Could not embed the Windows icon");
    }
}
