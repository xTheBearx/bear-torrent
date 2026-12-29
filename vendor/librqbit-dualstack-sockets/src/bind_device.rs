#[cfg(test)]
pub(crate) mod tests;

use crate::Error;
use std::{ffi::CString, num::NonZeroU32, str::FromStr};

#[derive(Debug, Clone)]
pub struct BindDevice {
    #[allow(unused)]
    index: NonZeroU32,
    #[allow(unused)]
    name: CString,
    // Bear Torrent patch: binding to a device on Windows.
    #[cfg(windows)]
    v4: std::net::Ipv4Addr,
}

impl BindDevice {
    #[cfg(not(windows))]
    pub fn new_from_name(name: &str) -> crate::Result<Self> {
        let name = CString::new(name).map_err(|_| Error::BindDeviceInvalid)?;

        let index = unsafe { libc::if_nametoindex(name.as_ptr()) };
        let index = NonZeroU32::new(index)
            .ok_or_else(|| Error::BindDeviceInvalidError(std::io::Error::last_os_error()))?;
        Ok(Self { index, name })
    }

    #[cfg(windows)]
    pub fn new_from_name(name: &str) -> crate::Result<Self> {
        use network_interface::{Addr, NetworkInterface, NetworkInterfaceConfig};
        let invalid = |e: &str| Error::BindDeviceInvalidError(std::io::Error::other(e.to_owned()));
        let all = NetworkInterface::show().map_err(|e| invalid(&e.to_string()))?;
        let found = all
            .into_iter()
            .find(|nic| nic.name == name)
            .ok_or_else(|| invalid("no such network"))?;
        let v4 = found.addr.iter().find_map(|a| match a {
            Addr::V4(a) => Some(a.ip),
            Addr::V6(_) => None,
        });
        Ok(Self {
            index: NonZeroU32::new(found.index).ok_or_else(|| invalid("no index"))?,
            name: CString::new(name).map_err(|_| Error::BindDeviceInvalid)?,
            v4: v4.ok_or_else(|| invalid("no IPv4 address"))?,
        })
    }

    /// Bear Torrent patch: the address that sockets must have, where choosing the device
    /// is not enough. Windows sends from an address only through the device that has it
    /// ("strong host sends"), and this keeps out what arrives on other devices.
    pub fn local_ip(&self) -> Option<std::net::IpAddr> {
        #[cfg(windows)]
        return Some(self.v4.into());
        #[cfg(not(windows))]
        None
    }

    pub fn index(&self) -> NonZeroU32 {
        self.index
    }

    pub fn name(&self) -> &str {
        // We constructed from a string so this can't fail
        unsafe { std::str::from_utf8_unchecked(self.name.to_bytes()) }
    }

    #[cfg(target_os = "macos")]
    pub fn bind_sref(&self, sref: &socket2::Socket, is_v6: bool) -> crate::Result<()> {
        if is_v6 {
            sref.bind_device_by_index_v6(Some(self.index))
                .map_err(Error::BindDeviceSetDeviceError)
        } else {
            sref.bind_device_by_index_v4(Some(self.index))
                .map_err(Error::BindDeviceSetDeviceError)
        }
    }

    #[cfg(not(any(target_os = "macos", windows)))]
    pub fn bind_sref(&self, sref: &socket2::Socket, _is_v6: bool) -> crate::Result<()> {
        let name = self.name.as_bytes_with_nul();
        sref.bind_device(Some(name))
            .map_err(Error::BindDeviceSetDeviceError)
    }

    // Bear Torrent patch. IPv4 only: an IPv6 socket that also carries IPv4 needs both
    // options, which is hard to rely on, so callers fall back to an IPv4 socket.
    #[cfg(windows)]
    pub fn bind_sref(&self, sref: &socket2::Socket, is_v6: bool) -> crate::Result<()> {
        use std::os::windows::io::AsRawSocket;
        use windows_sys::Win32::Networking::WinSock::{
            IP_UNICAST_IF, IPPROTO_IP, SOCKET_ERROR, setsockopt,
        };
        if is_v6 {
            return Err(Error::BindDeviceNotSupported);
        }
        // For IPv4 the number is in network byte order.
        let index = self.index.get().to_be_bytes();
        let result = unsafe {
            setsockopt(
                sref.as_raw_socket() as _,
                IPPROTO_IP,
                IP_UNICAST_IF,
                index.as_ptr(),
                index.len() as i32,
            )
        };
        if result == SOCKET_ERROR {
            return Err(Error::BindDeviceSetDeviceError(
                std::io::Error::last_os_error(),
            ));
        }
        Ok(())
    }
}

impl FromStr for BindDevice {
    type Err = crate::Error;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::new_from_name(s)
    }
}
