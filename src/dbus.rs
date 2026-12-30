//! Asks a Linux desktop to show a notification, over D-Bus. This is the only
//! message the app sends that way, so it does without a D-Bus library.

use anyhow::{bail, ensure, Context, Result};
use std::{
    io::{Read, Write},
    os::unix::net::UnixStream,
    os::{
        linux::net::SocketAddrExt, unix::fs::MetadataExt, unix::net::SocketAddr,
    },
    time::Duration,
};

/// The desktop may have to start its notification service first.
const PATIENCE: Duration = Duration::from_secs(20);
/// The only answers are short.
const MOST: usize = 1 << 20;

#[derive(Default)]
struct Bytes(Vec<u8>);

impl Bytes {
    fn align(&mut self, to: usize) {
        self.0.resize(self.0.len().next_multiple_of(to), 0);
    }

    fn number(&mut self, n: u32) {
        self.align(4);
        self.0.extend(n.to_le_bytes());
    }

    fn text(&mut self, text: &str) {
        // The protocol does not allow a zero inside.
        let text = text.replace('\0', "");
        self.number(text.len() as u32);
        self.0.extend(text.as_bytes());
        self.0.push(0);
    }

    fn signature(&mut self, text: &str) {
        self.0.push(text.len() as u8);
        self.0.extend(text.as_bytes());
        self.0.push(0);
    }

    /// One of the numbered facts at the start of a message.
    fn field(&mut self, code: u8, kind: &str, value: &str) {
        self.align(8);
        self.0.push(code);
        self.signature(kind);
        match kind {
            "g" => self.signature(value),
            _ => self.text(value),
        }
    }
}

struct Target {
    service: &'static str,
    path: &'static str,
    method: &'static str,
}

fn call(serial: u32, to: &Target, signature: &str, body: Bytes) -> Vec<u8> {
    let mut fields = Bytes::default();
    fields.field(1, "o", to.path);
    fields.field(2, "s", to.service);
    fields.field(3, "s", to.method);
    fields.field(6, "s", to.service);
    if !signature.is_empty() {
        fields.field(8, "g", signature);
    }
    // Little endian, a call, no flags, version 1.
    let mut all = Bytes(vec![b'l', 1, 0, 1]);
    all.number(body.0.len() as u32);
    all.number(serial);
    all.number(fields.0.len() as u32);
    // The fields start at 16, so they are aligned as they were alone.
    all.0.extend(fields.0);
    all.align(8);
    all.0.extend(body.0);
    all.0
}

/// Wait for the answer to the last call. Other messages, such as signals, are
/// skipped.
fn answer(bus: &mut UnixStream) -> Result<()> {
    loop {
        let mut head = [0; 16];
        bus.read_exact(&mut head)?;
        let number = |at: usize| {
            let bytes = head[at..at + 4].try_into().unwrap();
            match head[0] {
                b'B' => u32::from_be_bytes(bytes) as usize,
                _ => u32::from_le_bytes(bytes) as usize,
            }
        };
        let (body, fields) = (number(4), number(12));
        ensure!(body <= MOST && fields <= MOST, "an answer is too long");
        let mut rest = vec![0; fields.next_multiple_of(8) + body];
        bus.read_exact(&mut rest)?;
        match head[1] {
            2 => return Ok(()),
            3 => bail!("the desktop refused"),
            _ => {}
        }
    }
}

/// Undo the escapes of an address, such as %20.
fn unescape(text: &str) -> Option<Vec<u8>> {
    let mut bytes = text.bytes();
    let mut plain = Vec::new();
    while let Some(b) = bytes.next() {
        plain.push(if b == b'%' {
            let digits = [bytes.next()?, bytes.next()?];
            u8::from_str_radix(std::str::from_utf8(&digits).ok()?, 16).ok()?
        } else {
            b
        });
    }
    Some(plain)
}

/// The sockets in an address like `unix:path=/run/user/1000/bus,guid=…;…`.
fn sockets(address: &str) -> Vec<SocketAddr> {
    let one = |part: &str| {
        let options = part.strip_prefix("unix:")?;
        options.split(',').find_map(|option| {
            let (key, value) = option.split_once('=')?;
            let value = unescape(value)?;
            match key {
                "path" => {
                    use std::os::unix::ffi::OsStrExt;
                    SocketAddr::from_pathname(std::ffi::OsStr::from_bytes(
                        &value,
                    ))
                    .ok()
                }
                "abstract" => SocketAddr::from_abstract_name(&value).ok(),
                _ => None,
            }
        })
    };
    address.split(';').filter_map(one).collect()
}

fn session_bus() -> Result<UnixStream> {
    let mut found =
        sockets(&std::env::var("DBUS_SESSION_BUS_ADDRESS").unwrap_or_default());
    if let Some(folder) = std::env::var_os("XDG_RUNTIME_DIR") {
        found.extend(SocketAddr::from_pathname(
            std::path::Path::new(&folder).join("bus"),
        ));
    }
    let bus = found.iter().find_map(|a| UnixStream::connect_addr(a).ok());
    bus.context("no session bus")
}

fn connect(bus: &mut UnixStream) -> Result<()> {
    bus.set_read_timeout(Some(PATIENCE))?;
    bus.set_write_timeout(Some(PATIENCE))?;
    // Log in with the number of the user, in hexadecimal text. The bus checks
    // it itself.
    let user = std::fs::metadata("/proc/self")?.uid().to_string();
    let user: String = user.bytes().map(|b| format!("{b:02x}")).collect();
    bus.write_all(format!("\0AUTH EXTERNAL {user}\r\n").as_bytes())?;
    let mut line = Vec::new();
    while !line.ends_with(b"\r\n") {
        ensure!(line.len() < 1000, "not a session bus");
        let mut byte = [0];
        bus.read_exact(&mut byte)?;
        line.extend(byte);
    }
    ensure!(line.starts_with(b"OK "), "the bus refused the login");
    bus.write_all(b"BEGIN\r\n")?;

    let hello = Target {
        service: "org.freedesktop.DBus",
        path: "/org/freedesktop/DBus",
        method: "Hello",
    };
    bus.write_all(&call(1, &hello, "", Bytes::default()))?;
    answer(bus)
}

fn notification(title: &str, body: &str, icon: &str) -> Bytes {
    let mut args = Bytes::default();
    args.text("Bear Torrent");
    args.number(0); // Replaces no other.
    args.text(icon);
    args.text(title);
    args.text(body);
    args.number(0); // No buttons.
                    // One hint: which app this is.
    let mut hint = Bytes::default();
    hint.text("desktop-entry");
    hint.signature("s");
    hint.text(icon);
    args.number(hint.0.len() as u32);
    args.align(8);
    args.0.extend(hint.0);
    args.number(-1i32 as u32); // The desktop decides how long.
    args
}

fn send(
    mut bus: UnixStream,
    title: &str,
    body: &str,
    icon: &str,
) -> Result<()> {
    connect(&mut bus)?;
    let args = notification(title, body, icon);
    let notify = Target {
        service: "org.freedesktop.Notifications",
        path: "/org/freedesktop/Notifications",
        method: "Notify",
    };
    bus.write_all(&call(2, &notify, "susssasa{sv}i", args))?;
    answer(&mut bus)
}

/// `icon` is also the name of the app's desktop entry.
pub fn notify(title: &str, body: &str, icon: &str) -> Result<()> {
    send(session_bus()?, title, body, icon)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_read() {
        let found = sockets(
            "tcp:host=x;unix:guid=1,path=/run/a%20b;\
             unix:abstract=/tmp/x,guid=2",
        );
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].as_pathname().unwrap().to_str(), Some("/run/a b"));
        assert_eq!(found[1].as_abstract_name(), Some(&b"/tmp/x"[..]));
        for bad in [
            "",
            "unix:",
            "unix:path",
            "unix:path=%2",
            "unix:path=%zz",
            "junk",
        ] {
            assert!(sockets(bad).is_empty(), "{bad}");
        }
    }

    /// Plays the bus, and gives back everything that was sent to it.
    fn talk(replies: &[&[u8]]) -> (Result<()>, Vec<u8>) {
        let (ours, mut theirs) = UnixStream::pair().unwrap();
        for reply in replies {
            theirs.write_all(reply).unwrap();
        }
        theirs.shutdown(std::net::Shutdown::Write).unwrap();
        let result = send(ours, "Título", "a\0b", "bear");
        let mut sent = Vec::new();
        // An error if answers were left unread.
        let _ = theirs.read_to_end(&mut sent);
        (result, sent)
    }

    fn message(kind: u8, body: u32) -> Vec<u8> {
        let mut m = Bytes(vec![b'l', kind, 0, 1]);
        for n in [body, 1, 0] {
            m.number(n);
        }
        m.0.resize(16 + body.min(64) as usize, 0);
        m.0
    }

    #[test]
    fn a_notification_is_sent_and_bad_answers_end_it() {
        let (yes, signal, no) = (message(2, 4), message(4, 9), message(3, 0));
        let (result, sent) = talk(&[b"OK 1\r\n", &yes, &signal, &yes]);
        result.unwrap();
        for part in [
            "\0AUTH EXTERNAL ",
            "BEGIN\r\n",
            "Hello",
            "Notify",
            "Título",
            "\u{2}\0\0\0ab\0",
        ] {
            let part = part.as_bytes();
            assert!(sent.windows(part.len()).any(|w| w == part));
        }
        for bad in [
            &[&b"REJECTED\r\n"[..]][..],
            &[&[b'x'; 2000]],
            &[b"OK 1\r\n", &no],
            &[b"OK 1\r\n", &yes, &no],
            &[b"OK 1\r\n", &yes],
            &[b"OK 1\r\n", &message(2, u32::MAX)],
            &[],
        ] {
            assert!(talk(bad).0.is_err());
        }
    }
}
