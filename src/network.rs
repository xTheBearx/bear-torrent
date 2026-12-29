//! The network adapters that transfers can be limited to. Unless the user chooses
//! otherwise, that is a VPN.

use network_interface::{NetworkInterface, NetworkInterfaceConfig};
use std::{
    collections::BTreeMap,
    net::{IpAddr, UdpSocket},
};

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Adapter {
    pub name: String,
    pub index: u32,
    pub ip: IpAddr,
    pub vpn: bool,
}

/// What the user allows transfers to use.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub enum Choice {
    /// Any VPN, but nothing else.
    #[default]
    Vpn,
    Any,
    /// The adapter with this name.
    Adapter(String),
}

/// Where transfers may connect now.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Network {
    Any,
    Only(Adapter),
    /// The chosen adapter is missing or has no address. Without a name, it is any VPN.
    Missing(Option<String>),
}

impl Choice {
    pub fn save(&self) -> String {
        match self {
            Self::Vpn => "vpn".into(),
            Self::Any => "any".into(),
            Self::Adapter(name) => format!("adapter:{name}"),
        }
    }

    /// Anything unclear becomes the safe choice.
    pub fn load(text: Option<String>) -> Self {
        match text.as_deref() {
            Some("any") => Self::Any,
            Some(text) => match text.strip_prefix("adapter:") {
                Some(name) => Self::Adapter(name.into()),
                None => Self::Vpn,
            },
            None => Self::Vpn,
        }
    }
}

/// Addresses that only reach the same cable say nothing about being connected.
fn usable(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => !ip.is_link_local(),
        // The engine needs IPv4 to use one adapter on Windows.
        IpAddr::V6(ip) => !cfg!(windows) && !ip.is_unicast_link_local(),
    }
}

/// Networks between someone's own computers. They look like a VPN but do not carry
/// traffic to the internet, unless set up to. The user can still choose them.
fn private_mesh(text: &str, ips: &[IpAddr]) -> bool {
    let known = ["tailscale", "zerotier", "hamachi"];
    known.iter().any(|name| text.contains(name))
        // Tailscale's own range, as macOS gives every VPN the same kind of name.
        || ips.iter().any(|ip| {
            matches!(ip, IpAddr::V6(ip) if ip.segments()[..3] == [0xfd7a, 0x115c, 0xa1e0])
        })
}

/// `text` holds the name of the adapter and, on Windows, of its driver. `tunnel` is what
/// the system knows about it. A dial-up connection can be the normal way to the internet,
/// so it only counts when its name says VPN.
fn is_vpn(text: &str, tunnel: bool, ips: &[IpAddr]) -> bool {
    let text = text.to_lowercase();
    let named = ["vpn", "wireguard", "tap-windows"]
        .iter()
        .any(|word| text.contains(word));
    (tunnel || named) && !private_mesh(&text, ips)
}

/// The driver's name, and whether the adapter is a tunnel. None if it is switched off,
/// as it can keep its address then.
#[cfg(windows)]
fn kind(_: &str, index: u32) -> Option<(String, bool)> {
    use windows_sys::Win32::NetworkManagement::{
        IpHelper::{GetIfEntry2, MIB_IF_ROW2},
        Ndis::IfOperStatusUp,
    };
    /// IF_TYPE_PROP_VIRTUAL, which WireGuard, Wintun and OpenVPN's new driver use.
    const VIRTUAL: u32 = 53;
    let mut row = MIB_IF_ROW2 {
        InterfaceIndex: index,
        ..Default::default()
    };
    // SAFETY: the row is valid, and names the adapter by its index.
    if unsafe { GetIfEntry2(&mut row) } != 0 {
        return Some(Default::default());
    }
    if row.OperStatus != IfOperStatusUp {
        return None;
    }
    let end = row.Description.iter().position(|c| *c == 0);
    let text = &row.Description[..end.unwrap_or(row.Description.len())];
    Some((String::from_utf16_lossy(text), row.Type == VIRTUAL))
}

#[cfg(target_os = "linux")]
fn kind(name: &str, _: u32) -> Option<(String, bool)> {
    let read = |file| std::fs::read_to_string(format!("/sys/class/net/{name}/{file}"));
    // Whether the first bit is set.
    let first_bit = |file| {
        let text = read(file).ok()?;
        let bits = u32::from_str_radix(text.trim().trim_start_matches("0x"), 16);
        Some(bits.ok()? & 1 != 0)
    };
    // IFF_UP. The state also covers an unplugged cable, and is "unknown" for many VPNs.
    let down = read("operstate").is_ok_and(|text| text.trim() == "down");
    if down || first_bit("flags") == Some(false) {
        return None;
    }
    // IFF_TUN. Virtual machines use the other kind, IFF_TAP.
    let tun = first_bit("tun_flags") == Some(true);
    let wireguard = read("uevent").is_ok_and(|text| text.contains("DEVTYPE=wireguard"));
    Some((String::new(), tun || wireguard))
}

/// macOS has several of these for itself, but without a usable address.
#[cfg(not(any(windows, target_os = "linux")))]
fn kind(name: &str, _: u32) -> Option<(String, bool)> {
    let tunnel = ["utun", "ipsec"].iter().any(|kind| name.starts_with(kind));
    Some((String::new(), tunnel))
}

/// The connected adapters, by name. IPv4 addresses are preferred, as shorter.
pub fn adapters() -> Vec<Adapter> {
    // One adapter can be listed once for each address.
    let mut found = BTreeMap::<String, (u32, Vec<IpAddr>)>::new();
    for nic in NetworkInterface::show().unwrap_or_default() {
        let ips = nic.addr.iter().map(|a| a.ip());
        let ips = ips.filter(|ip| !nic.internal && !ip.is_loopback() && usable(*ip));
        let entry = found.entry(nic.name).or_insert((nic.index, Vec::new()));
        entry.1.extend(ips);
    }
    let found = found.into_iter().filter_map(|(name, (index, ips))| {
        let ip = *ips.iter().find(|ip| ip.is_ipv4()).or(ips.first())?;
        let (driver, tunnel) = kind(&name, index)?;
        let vpn = is_vpn(&format!("{name} {driver}"), tunnel, &ips);
        Some(Adapter {
            name,
            index,
            ip,
            vpn,
        })
    });
    found.collect()
}

/// The address that the system uses towards the internet. This sends nothing.
fn outgoing() -> Option<IpAddr> {
    let socket = UdpSocket::bind(("0.0.0.0", 0)).ok()?;
    socket.connect(("1.1.1.1", 9)).ok()?;
    Some(socket.local_addr().ok()?.ip())
}

pub fn find(choice: &Choice) -> Network {
    let found = match choice {
        Choice::Any => return Network::Any,
        Choice::Adapter(name) => adapters().into_iter().find(|a| a.name == *name),
        Choice::Vpn => {
            let mut vpns = adapters();
            vpns.retain(|a| a.vpn);
            // With several, the one that carries the system's own traffic.
            let main = (vpns.len() > 1).then(outgoing).flatten();
            let main = vpns.iter().position(|a| Some(a.ip) == main);
            (!vpns.is_empty()).then(|| vpns.swap_remove(main.unwrap_or(0)))
        }
    };
    match (found, choice) {
        (Some(adapter), _) => Network::Only(adapter),
        (None, Choice::Adapter(name)) => Network::Missing(Some(name.clone())),
        (None, _) => Network::Missing(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_adapter_is_never_any_network() {
        assert_eq!(find(&Choice::Any), Network::Any);
        let gone = Choice::Adapter("no such".into());
        assert_eq!(find(&gone), Network::Missing(Some("no such".into())));
        for a in adapters() {
            assert_eq!(find(&Choice::Adapter(a.name.clone())), Network::Only(a));
        }
        match find(&Choice::Vpn) {
            Network::Only(a) => assert!(a.vpn),
            other => assert_eq!(other, Network::Missing(None)),
        }
    }

    #[test]
    fn only_a_vpn_is_the_default() {
        for text in [None, Some(""), Some("junk"), Some("vpn")] {
            assert_eq!(Choice::load(text.map(String::from)), Choice::Vpn);
        }
        for choice in [Choice::Vpn, Choice::Any, Choice::Adapter("any".into())] {
            assert_eq!(Choice::load(Some(choice.save())), choice);
        }
    }

    #[test]
    fn vpns_are_recognized() {
        let v4 = ["10.2.0.2".parse().unwrap()];
        assert!(is_vpn("wg0 ", true, &v4));
        assert!(is_vpn("Ethernet 3 TAP-Windows Adapter V9", false, &v4));
        assert!(is_vpn("Work VPN", false, &v4));
        for normal in ["eth0 ", "Wi-Fi Intel(R) Wi-Fi 6", "ppp0 ", "docker0 "] {
            assert!(!is_vpn(normal, false, &v4), "{normal}");
        }
        assert!(!is_vpn("Tailscale Tailscale Tunnel", true, &v4));
        assert!(!is_vpn(
            "utun4 ",
            true,
            &["fd7a:115c:a1e0::1".parse().unwrap()]
        ));
    }
}
