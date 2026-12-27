//! What this computer is called, for the command that connects others.

/// The name by which other computers find this one.
#[cfg(windows)]
pub fn host_name() -> String {
    use windows_sys::Win32::System::SystemInformation::{ComputerNameDnsHostname, GetComputerNameExW};
    let mut name = [0_u16; 256];
    let mut length = name.len() as u32;
    // SAFETY: the buffer is as long as we say.
    let ok = unsafe { GetComputerNameExW(ComputerNameDnsHostname, name.as_mut_ptr(), &mut length) } != 0;
    if ok { text(&name, length) } else { machine_name() }
}

/// The name in reports. Not always the same: this one is short and in capital letters.
#[cfg(windows)]
pub fn machine_name() -> String {
    use windows_sys::Win32::System::WindowsProgramming::GetComputerNameW;
    let mut name = [0_u16; 256];
    let mut length = name.len() as u32;
    // SAFETY: the buffer is as long as we say.
    let ok = unsafe { GetComputerNameW(name.as_mut_ptr(), &mut length) } != 0;
    if ok { text(&name, length) } else { String::new() }
}

#[cfg(windows)]
fn text(name: &[u16], length: u32) -> String {
    String::from_utf16_lossy(name.get(..length as usize).unwrap_or_default())
}

#[cfg(not(windows))]
pub fn host_name() -> String {
    std::fs::read_to_string("/proc/sys/kernel/hostname").map(|name| name.trim().to_owned()).unwrap_or_default()
}

#[cfg(not(windows))]
pub fn machine_name() -> String {
    host_name().split('.').next().unwrap_or_default().to_owned()
}

/// An IPv4 address of this computer, from an adapter with a gateway if there is one.
#[cfg(windows)]
pub fn local_address() -> String {
    use windows_sys::Win32::NetworkManagement::IpHelper::{
        GetAdaptersAddresses, GAA_FLAG_INCLUDE_GATEWAYS, GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER, GAA_FLAG_SKIP_MULTICAST, IF_TYPE_SOFTWARE_LOOPBACK, IP_ADAPTER_ADDRESSES_LH,
    };
    use windows_sys::Win32::NetworkManagement::Ndis::IfOperStatusUp;
    use windows_sys::Win32::Networking::WinSock::{AF_INET, AF_UNSPEC, SOCKADDR_IN, SOCKET_ADDRESS};

    // SAFETY: only for addresses in the list that Windows has filled in.
    unsafe fn v4(address: &SOCKET_ADDRESS) -> Option<std::net::Ipv4Addr> {
        if address.lpSockaddr.is_null() || (*address.lpSockaddr).sa_family != AF_INET {
            return None;
        }
        Some(u32::from_be((*address.lpSockaddr.cast::<SOCKADDR_IN>()).sin_addr.S_un.S_addr).into())
    }

    let flags = GAA_FLAG_INCLUDE_GATEWAYS | GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
    let mut size = 16 * 1024_u32;
    let mut best: Option<(bool, std::net::Ipv4Addr)> = None;
    for _ in 0..3 {
        // Of u64, because the list has to be aligned.
        let mut list = vec![0_u64; size as usize / 8 + 1];
        let first = list.as_mut_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
        // SAFETY: the buffer has at least `size` bytes. On success, all pointers in it are null or valid while it lives.
        unsafe {
            if GetAdaptersAddresses(u32::from(AF_UNSPEC), flags, std::ptr::null(), first, &mut size) != 0 {
                continue; // Too small. `size` now says what it takes.
            }
            let mut next = first.cast_const();
            while let Some(adapter) = next.as_ref() {
                next = adapter.Next;
                if adapter.OperStatus != IfOperStatusUp || adapter.IfType == IF_TYPE_SOFTWARE_LOOPBACK {
                    continue;
                }
                let mut has_gateway = false;
                let mut gateway = adapter.FirstGatewayAddress.cast_const();
                while let Some(g) = gateway.as_ref() {
                    has_gateway |= v4(&g.Address).is_none_or(|a| !a.is_unspecified());
                    gateway = g.Next;
                }
                let mut unicast = adapter.FirstUnicastAddress.cast_const();
                while let Some(u) = unicast.as_ref() {
                    if let Some(address) = v4(&u.Address) {
                        if best.is_none_or(|b| has_gateway && !b.0) {
                            best = Some((has_gateway, address));
                        }
                    }
                    unicast = u.Next;
                }
            }
        }
        break;
    }
    best.map_or_else(address_on_the_way, |b| b.1.to_string())
}

#[cfg(not(windows))]
pub fn local_address() -> String {
    address_on_the_way()
}

fn address_on_the_way() -> String {
    // This sends nothing. The system only chooses the way, and with it our address.
    let way = std::net::UdpSocket::bind("0.0.0.0:0").and_then(|socket| {
        socket.connect("192.0.2.1:9")?;
        socket.local_addr()
    });
    way.map_or_else(|_| "127.0.0.1".into(), |address| address.ip().to_string())
}
