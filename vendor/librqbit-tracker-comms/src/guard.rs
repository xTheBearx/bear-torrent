//! Bear Torrent patch: limits on what a torrent's trackers can make us do.
//!
//! Anyone can put any address in a torrent. Without limits it could send requests
//! to a router or another service on the local network, exhaust memory with an
//! endless reply, or make us repeat a request in a tight loop.

use std::{
    net::{IpAddr, Ipv4Addr, SocketAddr},
    time::Duration,
};

use anyhow::{Context, ensure};
use librqbit_dualstack_sockets::BindDevice;
use url::{Host, Url};

pub const MAX_TRACKERS: usize = 50;
const MAX_REPLY: usize = 2 * 1024 * 1024;
const MAX_REDIRECTS: usize = 5;
const TIMEOUT: Duration = Duration::from_secs(60);

pub fn interval(seconds: u64) -> Duration {
    Duration::from_secs(seconds.clamp(60, 24 * 60 * 60))
}

/// An address on the internet, as opposed to this computer or its network.
pub fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            let [a, b, c, _] = ip.octets();
            !(a == 0
                || a == 10
                || a == 127
                || a >= 224
                || (a == 100 && (64..128).contains(&b))
                || (a == 169 && b == 254)
                || (a == 172 && (16..32).contains(&b))
                || (a == 192 && b == 168)
                || (a == 192 && b == 0 && c == 0)
                || (a == 198 && (b == 18 || b == 19)))
        }
        IpAddr::V6(ip) => {
            let s = ip.segments();
            let embedded = |hi: u16, lo: u16| {
                is_public(Ipv4Addr::from((u32::from(hi) << 16) | u32::from(lo)).into())
            };
            match s {
                // IPv4 inside IPv6: compatible, mapped, NAT64 and 6to4.
                [0, 0, 0, 0, 0, 0 | 0xffff, hi, lo] => embedded(hi, lo),
                [0x64, 0xff9b, 0, 0, 0, 0, hi, lo] => embedded(hi, lo),
                [0x2002, hi, lo, ..] => embedded(hi, lo),
                // Everything else on the internet is in 2000::/3.
                [first, ..] => first & 0xe000 == 0x2000,
            }
        }
    }
}

/// Peers a tracker may send us to. Only a local tracker may name this computer.
pub fn usable_peer(peer: SocketAddr, local_tracker: bool) -> bool {
    let ip = peer.ip().to_canonical();
    let nowhere = match ip {
        IpAddr::V4(ip) => ip.octets()[0] == 0 || ip.octets()[0] >= 224,
        IpAddr::V6(ip) => ip.is_unspecified() || ip.is_multicast(),
    };
    peer.port() != 0 && !nowhere && (local_tracker || !ip.is_loopback())
}

/// A request to the local network must look like a plain announce. That still
/// allows home trackers, but not commands to a router's web page.
fn check(url: &Url, addrs: &[SocketAddr]) -> anyhow::Result<bool> {
    ensure!(
        matches!(url.scheme(), "http" | "https"),
        "unsupported tracker redirect"
    );
    let local = !addrs.iter().all(|a| is_public(a.ip()));
    ensure!(
        !local || (url.path() == "/announce" && url.query().is_none()),
        "blocked a tracker request to the local network"
    );
    Ok(local)
}

async fn resolve(url: &Url) -> anyhow::Result<Vec<SocketAddr>> {
    let port = url.port_or_known_default().context("missing port")?;
    let addrs: Vec<_> = match url.host().context("missing host")? {
        Host::Ipv4(ip) => vec![(ip, port).into()],
        Host::Ipv6(ip) => vec![(ip, port).into()],
        Host::Domain(name) => tokio::net::lookup_host((name, port)).await?.collect(),
    };
    ensure!(!addrs.is_empty(), "tracker has no address");
    Ok(addrs)
}

/// Fetch an announce reply. `tracker` is `url` before our own query was added.
/// Also returns whether the tracker is on the local network.
/// Connects only through `device`, if there is one.
pub async fn get(
    mut url: Url,
    tracker: &Url,
    device: Option<&BindDevice>,
) -> anyhow::Result<(Vec<u8>, bool)> {
    let mut checked = tracker.clone();
    for _ in 0..=MAX_REDIRECTS {
        let mut addrs = resolve(&url).await?;
        let local = check(&checked, &addrs)?;
        // Bear Torrent patch: a proxy would look the name up again, past the
        // check, and would not use the chosen connection.
        let mut client = reqwest::Client::builder()
            .no_proxy()
            .user_agent(concat!("rqbit/", env!("CARGO_PKG_VERSION")))
            .redirect(reqwest::redirect::Policy::none())
            .timeout(TIMEOUT);
        if let Some(device) = device {
            #[cfg(not(windows))]
            {
                client = client.interface(device.name());
            }
            if let Some(ip) = device.local_ip() {
                addrs.retain(|a| a.is_ipv4() == ip.is_ipv4());
                ensure!(!addrs.is_empty(), "tracker has no usable address");
                client = client.local_address(ip);
            }
        }
        // Connect only to the addresses just checked. A second lookup could differ.
        if let Some(Host::Domain(name)) = url.host() {
            client = client.resolve_to_addrs(name, &addrs);
        }
        let mut response = client.build()?.get(url.clone()).send().await?;
        if response.status().is_redirection() {
            let next = response
                .headers()
                .get("location")
                .and_then(|l| l.to_str().ok())
                .context("tracker redirect without an address")?;
            url = url.join(next)?;
            checked = url.clone();
            continue;
        }
        ensure!(
            response.status().is_success(),
            "tracker responded with {:?}",
            response.status()
        );
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await? {
            ensure!(
                body.len() + chunk.len() <= MAX_REPLY,
                "tracker reply is too large"
            );
            body.extend_from_slice(&chunk);
        }
        return Ok((body, local));
    }
    anyhow::bail!("too many tracker redirects")
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[test]
    fn local_addresses_are_recognised() {
        for ip in [
            "0.0.0.0", "10.1.2.3", "100.64.0.1", "127.0.0.1", "169.254.169.254", "172.16.0.1",
            "192.168.1.1", "224.0.0.1", "255.255.255.255", "::", "::1", "fe80::1", "fd00::1",
            "ff02::1", "::ffff:192.168.1.1", "64:ff9b::7f00:1", "2002:c0a8:101::",
        ] {
            assert!(!is_public(ip.parse().unwrap()), "{ip}");
        }
        for ip in ["1.1.1.1", "172.32.0.1", "2606:4700::1111", "::ffff:8.8.8.8"] {
            assert!(is_public(ip.parse().unwrap()), "{ip}");
        }
    }

    #[test]
    fn only_plain_announces_reach_the_local_network() {
        let home = ["192.168.1.1:80".parse().unwrap()];
        let mixed = ["1.1.1.1:80".parse().unwrap(), home[0]];
        let public = [mixed[0]];
        let ok = |url: &str, addrs: &[SocketAddr]| check(&Url::parse(url).unwrap(), addrs);
        assert!(ok("http://router/announce", &home).unwrap());
        assert!(!ok("http://example.org/key/announce?a=b", &public).unwrap());
        for bad in ["http://router/reboot", "http://router/announce?cmd=reboot"] {
            assert!(ok(bad, &home).is_err());
            assert!(ok(bad, &mixed).is_err());
        }
        assert!(ok("file:///announce", &public).is_err());
    }

    #[test]
    fn useless_peers_and_intervals_are_refused() {
        let peer = |s: &str, local| usable_peer(s.parse().unwrap(), local);
        assert!(peer("1.2.3.4:5", false) && peer("192.168.1.9:5", false));
        assert!(!peer("127.0.0.1:22", false) && !peer("[::ffff:127.0.0.1]:22", false));
        assert!(peer("127.0.0.1:22", true));
        assert!(!peer("1.2.3.4:0", true) && !peer("0.0.0.0:5", true));
        assert_eq!(interval(0).as_secs(), 60);
        assert_eq!(interval(u64::MAX).as_secs(), 86400);
    }

    /// Answer every connection with the same bytes, and count them.
    async fn serve(reply: Vec<u8>) -> (Url, std::sync::Arc<std::sync::atomic::AtomicUsize>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/announce", listener.local_addr().unwrap());
        let hits = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let count = hits.clone();
        tokio::spawn(async move {
            loop {
                let (mut s, _) = listener.accept().await.unwrap();
                count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let reply = reply.clone();
                tokio::spawn(async move {
                    let _ = s.read(&mut [0; 4096]).await;
                    let _ = s.write_all(&reply).await;
                });
            }
        });
        (Url::parse(&url).unwrap(), hits)
    }

    #[tokio::test]
    async fn replies_and_redirects_are_limited() {
        use std::sync::atomic::Ordering::SeqCst;
        let (good, _) = serve(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nde".to_vec()).await;
        assert_eq!(get(good.clone(), &good, None).await.unwrap(), (b"de".to_vec(), true));

        let mut endless = b"HTTP/1.1 200 OK\r\n\r\n".to_vec();
        endless.resize(MAX_REPLY + 100, b'x');
        let (big, _) = serve(endless).await;
        let error = get(big.clone(), &big, None).await.unwrap_err().to_string();
        assert!(error.contains("too large"), "{error}");

        // A tracker must not be able to bounce us to another local page.
        let (victim, hits) = serve(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n".to_vec()).await;
        let to = victim.join("/reboot").unwrap();
        let (bounce, _) = serve(format!("HTTP/1.1 302 Found\r\nLocation: {to}\r\n\r\n").into()).await;
        let error = get(bounce.clone(), &bounce, None).await.unwrap_err().to_string();
        assert!(error.contains("local network"), "{error}");
        assert_eq!(hits.load(SeqCst), 0);
    }
}
