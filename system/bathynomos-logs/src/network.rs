//! Where the program listens, and whom it answers.

use std::net::{IpAddr, Ipv4Addr, UdpSocket};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::Context as _;
use if_addrs::{IfAddr, Ifv4Addr};

/// An address of the documentation (RFC 5737), to learn by which interface the console
/// reaches the others. Nothing is sent to it.
const ELSEWHERE: (Ipv4Addr, u16) = (Ipv4Addr::new(192, 0, 2, 1), 9);

/// Between two looks for an address.
const INTERVAL: Duration = Duration::from_millis(500);

/// The network of one interface of the console.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Home {
    pub address: Ipv4Addr,
    mask: u32,
}

impl Home {
    /// The network of the console, `patience` being how long it may take to come.
    pub fn wait(patience: Duration) -> anyhow::Result<Option<Self>> {
        let deadline = Instant::now() + patience;
        loop {
            let home = Self::find()?;
            if home.is_some() || Instant::now() >= deadline {
                return Ok(home);
            }
            thread::sleep(INTERVAL);
        }
    }

    /// That of the interface which leads out of the console, else the first one.
    fn find() -> anyhow::Result<Option<Self>> {
        let interfaces = if_addrs::get_if_addrs().context("cannot read the addresses")?;
        let addresses = interfaces
            .into_iter()
            .filter_map(|interface| match interface.addr {
                IfAddr::V4(address) => Self::of(&address),
                IfAddr::V6(_) => None,
            })
            .collect();
        Ok(Self::choose(addresses, leads_out()))
    }

    /// Only an address that the internet does not route is one of a home.
    fn of(address: &Ifv4Addr) -> Option<Self> {
        (address.ip.is_private() || address.ip.is_link_local()).then(|| Self {
            address: address.ip,
            mask: address.netmask.to_bits(),
        })
    }

    fn choose(homes: Vec<Self>, leads_out: Option<Ipv4Addr>) -> Option<Self> {
        let first = homes.first().copied();
        homes
            .into_iter()
            .find(|home| Some(home.address) == leads_out)
            .or(first)
    }

    /// Whether `peer` is on the same network.
    pub fn holds(&self, peer: IpAddr) -> bool {
        let IpAddr::V4(peer) = peer else {
            return false;
        };
        peer.to_bits() & self.mask == self.address.to_bits() & self.mask
    }
}

fn leads_out() -> Option<Ipv4Addr> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    socket.connect(ELSEWHERE).ok()?;
    match socket.local_addr().ok()?.ip() {
        IpAddr::V4(address) => Some(address),
        IpAddr::V6(_) => None,
    }
}

#[cfg(test)]
impl Home {
    pub fn new(address: Ipv4Addr, prefix: u32) -> Self {
        Self {
            address,
            mask: u32::MAX << (32 - prefix),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_devices_of_the_same_network_are_answered() {
        let home = Home::new(Ipv4Addr::new(192, 168, 1, 20), 24);
        for (peer, held) in [
            ("192.168.1.7", true),
            ("192.168.2.7", false),
            ("8.8.8.8", false),
            ("::ffff:192.168.1.7", false),
            ("fe80::1", false),
        ] {
            assert_eq!(
                peer.parse().map(|peer| home.holds(peer)),
                Ok(held),
                "{peer}"
            );
        }
    }

    #[test]
    fn the_interface_that_leads_out_comes_first() {
        let cable = Home::new(Ipv4Addr::new(192, 168, 1, 20), 24);
        let wifi = Home::new(Ipv4Addr::new(10, 0, 0, 2), 8);
        let choose = |leads_out| Home::choose(vec![cable, wifi], leads_out);
        assert_eq!(choose(Some(wifi.address)), Some(wifi));
        assert_eq!(choose(None), Some(cable));
        assert_eq!(choose(Some(Ipv4Addr::new(100, 64, 0, 1))), Some(cable));
        assert_eq!(Home::choose(Vec::new(), None), None);
    }

    #[test]
    fn a_public_address_is_not_one_of_a_home() {
        let of = |ip: Ipv4Addr| {
            Home::of(&Ifv4Addr {
                ip,
                netmask: Ipv4Addr::new(255, 255, 255, 0),
                prefixlen: 24,
                broadcast: None,
            })
        };
        assert!(of(Ipv4Addr::new(172, 16, 0, 1)).is_some());
        assert!(of(Ipv4Addr::new(203, 0, 113, 5)).is_none());
        assert!(of(Ipv4Addr::LOCALHOST).is_none());
    }
}
