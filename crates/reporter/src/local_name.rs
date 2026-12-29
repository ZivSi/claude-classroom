//! Asks the local network for "NAME.local" (multicast DNS), which Windows computers and Macs answer themselves. The
//! system's own way would also ask a name server, which can be on the internet. No router passes on what is sent here.

use std::net::{Ipv4Addr, SocketAddr, ToSocketAddrs, UdpSocket};
use std::time::{Duration, Instant};

const EVERYONE: (Ipv4Addr, u16) = (Ipv4Addr::new(224, 0, 0, 251), 5353);

pub fn look_up(name: &str, port: u16) -> Vec<SocketAddr> {
    let Some(question) = question(name) else { return Vec::new() };
    let Ok(socket) = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)) else { return Vec::new() };
    let mut answer = [0u8; 1500];
    // Packets can get lost, so it asks three times.
    for wait in [250, 500, 750] {
        if socket.send_to(&question, EVERYONE).is_err() {
            return Vec::new();
        }
        let until = Instant::now() + Duration::from_millis(wait);
        while let Some(left) = until.checked_duration_since(Instant::now()).filter(|l| !l.is_zero()) {
            let _ = socket.set_read_timeout(Some(left));
            let Ok((size, _)) = socket.recv_from(&mut answer) else { break };
            let found = addresses(answer.get(..size).unwrap_or_default(), name).unwrap_or_default();
            if !found.is_empty() {
                return found.into_iter().map(|a| SocketAddr::from((a, port))).collect();
            }
        }
    }
    Vec::new()
}

/// Asks the name server of the network. That could be on the internet, so only after the person has said that this name is in their own network.
pub fn ask_name_server(name: &str, port: u16) -> Vec<SocketAddr> {
    let (send, receive) = std::sync::mpsc::channel();
    let name = name.to_owned();
    let work = move || drop(send.send((name.as_str(), port).to_socket_addrs().map(|all| all.take(8).collect()).unwrap_or_default()));
    // Without a server, Windows can think about it for very long.
    match std::thread::Builder::new().stack_size(256 * 1024).spawn(work) {
        Ok(_) => receive.recv_timeout(Duration::from_secs(8)).unwrap_or_default(),
        Err(_) => Vec::new(),
    }
}

fn question(name: &str) -> Option<Vec<u8>> {
    let mut packet = vec![0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0];
    for label in name.split('.') {
        packet.push(u8::try_from(label.len()).ok().filter(|l| (1..64).contains(l))?);
        packet.extend_from_slice(label.as_bytes());
    }
    // The end of the name, type A, and class IN with the wish to be answered directly.
    packet.extend_from_slice(&[0, 0, 1, 0x80, 1]);
    Some(packet)
}

/// None if the packet makes no sense.
fn addresses(packet: &[u8], wanted: &str) -> Option<Vec<Ipv4Addr>> {
    let number = |at: usize| Some(u16::from_be_bytes([*packet.get(at)?, *packet.get(at + 1)?]));
    if number(2)? & 0x8000 == 0 {
        return None; // A question
    }
    let mut at = 12;
    for _ in 0..number(4)? {
        at = read_name(packet, at)?.1 + 4;
    }
    let mut found = Vec::new();
    // Answers, authorities and extras look the same.
    for _ in 0..u32::from(number(6)?) + u32::from(number(8)?) + u32::from(number(10)?) {
        let (name, next) = read_name(packet, at)?;
        let size = usize::from(number(next + 8)?);
        let data = packet.get(next + 10..next + 10 + size)?;
        if let (1, true, Ok(address)) = (number(next)?, name.to_lowercase() == wanted.to_lowercase(), <[u8; 4]>::try_from(data)) {
            found.push(Ipv4Addr::from(address));
        }
        at = next + 10 + size;
    }
    Some(found)
}

/// The name and where the packet goes on after it. A name can end with a pointer to another one.
fn read_name(packet: &[u8], mut at: usize) -> Option<(String, usize)> {
    let mut name = String::new();
    let mut next = None;
    for _ in 0..64 {
        let length = *packet.get(at)?;
        if length >= 0xC0 {
            next = next.or(Some(at + 2));
            at = usize::from(length & 0x3F) << 8 | usize::from(*packet.get(at + 1)?);
            continue;
        }
        at += 1;
        if length == 0 {
            return Some((name, next.unwrap_or(at)));
        }
        if !name.is_empty() {
            name.push('.');
        }
        let label = packet.get(at..at + usize::from(length))?;
        name.push_str(&String::from_utf8_lossy(label));
        at += usize::from(length);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_are_read_and_nonsense_does_no_harm() {
        assert_eq!(b"\0\0\0\0\0\x01\0\0\0\0\0\0\x02pc\x05local\0\0\x01\x80\x01".to_vec(), question("pc.local").unwrap());
        assert!(question(&"x".repeat(64)).is_none() && question("a..b").is_none());
        // With the question repeated, a pointer to its name, an IPv6 address and one of somebody else.
        let mut answer = b"\0\0\x84\0\0\x01\0\x03\0\0\0\0\x02PC\x05local\0\0\x01\0\x01".to_vec();
        answer.extend_from_slice(b"\xC0\x0C\0\x1C\x80\x01\0\0\0\x78\0\x10\xFE\x80\0\0\0\0\0\0\0\0\0\0\0\0\0\x01");
        answer.extend_from_slice(b"\xC0\x0C\0\x01\x80\x01\0\0\0\x78\0\x04\xC0\xA8\x01\x05");
        answer.extend_from_slice(b"\x01x\xC0\x0F\0\x01\x80\x01\0\0\0\x78\0\x04\x01\x02\x03\x04");
        assert_eq!(Some(vec![Ipv4Addr::new(192, 168, 1, 5)]), addresses(&answer, "pc.local"));
        for end in 0..answer.len() {
            assert_eq!(None, addresses(&answer[..end], "pc.local"));
        }
        let foreign = "\0\0\u{0}\0\0\0\0\x01\0\0\0\0\x07KÜCHE1\x05local\0\0\x01\0\x01\0\0\0\x78\0\x04\x0A\x01\x02\x03";
        let mut foreign = foreign.as_bytes().to_vec();
        foreign[2] = 0x84;
        assert_eq!(Some(vec![Ipv4Addr::new(10, 1, 2, 3)]), addresses(&foreign, "küche1.local"));
        assert_eq!(None, read_name(b"\xC0\0", 0)); // Points to itself.
        assert_eq!(None, addresses(&question("pc.local").unwrap(), "pc.local"));
    }
}
