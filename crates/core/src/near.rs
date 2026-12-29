//! What counts as near. The program is airgapped: it talks to this computer and to those in the same local network, and to nobody else.

use std::net::{IpAddr, Ipv4Addr};

pub const TOO_FAR: &str = "this is not an address in your own network. Claude Classroom never goes further. Use the name of the PC, like MY-PC, or its address, like 192.168.1.5.";

/// Addresses that no router passes on to the internet. Also not those that providers and some VPNs share (100.64.0.0/10).
pub fn is_near(address: IpAddr) -> bool {
    match address.to_canonical() {
        IpAddr::V4(v4) => v4.is_loopback() || v4.is_private() || v4.is_link_local(),
        IpAddr::V6(v6) => v6.is_loopback() || v6.is_unique_local() || v6.is_unicast_link_local(),
    }
}

/// One computer, wherever it is. Closed networks, such as those of companies, also use addresses that are not near for us. The person has to say so.
pub fn is_one_computer(address: IpAddr) -> bool {
    let address = address.to_canonical();
    !address.is_unspecified() && !address.is_multicast() && address != IpAddr::V4(Ipv4Addr::BROADCAST)
}

/// For a visitor. At home a computer can also have a public address of the new kind: it is near if ours starts the same way.
pub fn is_neighbour(visitor: IpAddr, own: IpAddr) -> bool {
    is_near(visitor)
        || match (visitor.to_canonical(), own.to_canonical()) {
            (IpAddr::V6(visitor), IpAddr::V6(own)) => visitor.segments()[..4] == own.segments()[..4],
            _ => false,
        }
}

/// The name of a PC. One with a dot would have to be asked for at a name server, which can be on the internet.
pub fn is_near_name(name: &str) -> bool {
    let name = name.trim_end_matches('.').to_ascii_lowercase();
    match name.parse::<Ipv4Addr>() {
        Ok(address) => is_near(address.into()),
        Err(_) => !name.strip_suffix(".local").unwrap_or(&name).contains('.'),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_local_network_is_near() {
        let near = |text: &str| is_near(text.parse().unwrap());
        for text in ["127.0.0.1", "10.1.2.3", "172.16.0.1", "172.31.255.255", "192.168.1.5", "169.254.3.4", "::1", "fe80::1", "fd12::1", "::ffff:192.168.1.5"] {
            assert!(near(text), "{text}");
        }
        for text in ["8.8.8.8", "172.32.0.1", "192.169.0.1", "100.64.0.1", "0.0.0.0", "224.0.0.1", "255.255.255.255", "::", "2001:db8::1", "::ffff:8.8.8.8", "64:ff9b::808:808", "ff02::1"] {
            assert!(!near(text), "{text}");
        }
    }

    #[test]
    fn everybody_at_once_is_no_computer() {
        let one = |text: &str| is_one_computer(text.parse().unwrap());
        assert!(["100.64.0.1", "20.1.2.3", "2001:db8::1", "10.0.0.1"].iter().all(|a| one(a)));
        assert!(["0.0.0.0", "224.0.0.1", "255.255.255.255", "::", "ff02::1", "::ffff:224.0.0.1"].iter().all(|a| !one(a)));
    }

    #[test]
    fn visitors_with_our_own_beginning_are_neighbours() {
        let own = "2001:db8:1:2::5".parse().unwrap();
        assert!(is_neighbour("2001:db8:1:2:ffff::9".parse().unwrap(), own) && is_neighbour("192.168.0.2".parse().unwrap(), own));
        assert!(!is_neighbour("2001:db8:1:3::9".parse().unwrap(), own) && !is_neighbour("8.8.8.8".parse().unwrap(), "8.8.8.9".parse().unwrap()));
    }

    #[test]
    fn names_of_websites_are_never_looked_up() {
        assert!(["my-pc", "MY-PC.local", "pc.local.", "localhost", "192.168.1.5"].iter().all(|n| is_near_name(n)));
        assert!(["example.com", "pc.lan", "pc.example.local", "8.8.8.8", "local.example.com", "evil.com.", "xlocal.net"].iter().all(|n| !is_near_name(n)));
    }
}
