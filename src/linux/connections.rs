//! Open ports and connections, and which program owns each one.

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

#[derive(Clone, Copy, PartialEq, Eq, Debug, PartialOrd, Ord)]
pub enum Exposure {
    /// Listening on every address, or on a public one.
    Network,
    /// Listening on one private address.
    Lan,
    /// Only this computer can reach it.
    Local,
    /// A UDP port the system picked for a program that is mostly sending,
    /// such as a browser. Nobody knows its number, but it isn't closed.
    Temporary,
    /// Not listening.
    None,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Connection {
    pub proto: &'static str,
    pub local: IpAddr,
    pub local_port: u16,
    pub remote: IpAddr,
    pub remote_port: u16,
    pub state: &'static str,
    pub uid: u32,
    pub pid: Option<i32>,
    pub process: String,
    pub exposure: Exposure,
}

const STATES: [&str; 12] = [
    "?", "Established", "Connecting", "Handshake", "Closing (FIN 1)", "Closing (FIN 2)", "Time wait", "Closed", "Close wait", "Last ACK", "Listening", "Closing",
];

pub fn list() -> Result<Vec<Connection>, String> {
    let mut owners: HashMap<u64, i32> = HashMap::new();
    for p in std::fs::read_dir("/proc").into_iter().flatten().flatten() {
        let Some(pid) = p.file_name().to_str().and_then(|n| n.parse().ok()) else { continue };
        for f in std::fs::read_dir(p.path().join("fd")).into_iter().flatten().flatten() {
            if let Ok(t) = std::fs::read_link(f.path())
                && let Some(i) = t.to_str().and_then(|t| t.strip_prefix("socket:[")?.strip_suffix(']')?.parse().ok())
            {
                owners.insert(i, pid);
            }
        }
    }
    let picked = super::read("/proc/sys/net/ipv4/ip_local_port_range").and_then(|s| {
        let mut n = s.split_whitespace().map(|x| x.parse::<u16>());
        Some(n.next()?.ok()?..=n.next()?.ok()?)
    });
    let picked = picked.unwrap_or(32768..=60999);
    let mut out = vec![];
    for (file, proto) in [("tcp", "TCP"), ("tcp6", "TCP 6"), ("udp", "UDP"), ("udp6", "UDP 6")] {
        let Ok(s) = std::fs::read_to_string(format!("/proc/net/{file}")) else { continue };
        for (mut c, inode) in s.lines().skip(1).filter_map(|l| parse(l, proto)) {
            c.pid = owners.get(&inode).copied();
            if proto.starts_with("UDP") && c.exposure == Exposure::Network && c.pid.is_some() && picked.contains(&c.local_port) && port_name(c.local_port).is_empty() {
                c.exposure = Exposure::Temporary;
            }
            c.process = c.pid.and_then(super::procs::stat).map(|s| s.name).unwrap_or_default();
            out.push(c);
        }
    }
    out.sort_by_key(|c| (c.exposure, c.local_port, c.proto));
    Ok(out)
}

/// Addresses are hex words in the machine's own byte order.
fn addr(s: &str) -> Option<(IpAddr, u16)> {
    let (a, p) = s.split_once(':')?;
    let mut b = vec![];
    for i in (0..a.len()).step_by(8) {
        b.extend(u32::from_str_radix(a.get(i..i + 8)?, 16).ok()?.to_ne_bytes());
    }
    let ip = match b.len() {
        4 => IpAddr::V4(Ipv4Addr::from(<[u8; 4]>::try_from(b).ok()?)),
        16 => {
            let v6 = Ipv6Addr::from(<[u8; 16]>::try_from(b).ok()?);
            v6.to_ipv4_mapped().map_or(IpAddr::V6(v6), IpAddr::V4)
        }
        _ => return None,
    };
    Some((ip, u16::from_str_radix(p, 16).ok()?))
}

fn exposure(ip: IpAddr) -> Exposure {
    if ip.is_loopback() {
        return Exposure::Local;
    }
    let private = match ip {
        // Multicast groups like mDNS stay on the local network.
        IpAddr::V4(v) => v.is_private() || v.is_link_local() || v.is_multicast(),
        IpAddr::V6(v) => (v.segments()[0] & 0xfe00) == 0xfc00 || (v.segments()[0] & 0xffc0) == 0xfe80,
    };
    if private { Exposure::Lan } else { Exposure::Network }
}

fn parse(line: &str, proto: &'static str) -> Option<(Connection, u64)> {
    let f: Vec<&str> = line.split_whitespace().collect();
    let (local, local_port) = addr(f.get(1)?)?;
    let (remote, remote_port) = addr(f.get(2)?)?;
    let st = usize::from_str_radix(f.get(3)?, 16).ok()?;
    let udp = proto.starts_with("UDP");
    // UDP has no listening state: a socket without a peer accepts from anyone.
    let listening = if udp { remote_port == 0 } else { st == 10 };
    Some((
        Connection {
            proto,
            local,
            local_port,
            remote,
            remote_port,
            state: if udp { if listening { "Open" } else { "Connected" } } else { STATES.get(st).unwrap_or(&"?") },
            uid: f.get(7)?.parse().ok()?,
            pid: None,
            process: String::new(),
            exposure: if listening { exposure(local) } else { Exposure::None },
        },
        f.get(9)?.parse().ok()?,
    ))
}

/// Names for ports people actually meet.
pub fn port_name(p: u16) -> &'static str {
    match p {
        22 => "SSH", 25 => "Mail (SMTP)", 53 => "DNS", 67 | 68 => "DHCP", 80 => "HTTP", 123 => "Time (NTP)", 137..=139 => "NetBIOS", 443 => "HTTPS",
        445 => "File sharing (SMB)", 546 | 547 => "DHCPv6", 631 => "Printing (CUPS)", 1714..=1764 => "KDE Connect", 1900 => "SSDP", 2049 => "NFS", 3000 => "Dev server",
        3306 => "MySQL", 3389 => "Remote Desktop", 5353 => "mDNS", 5355 => "LLMNR", 5432 => "PostgreSQL", 5900..=5905 => "VNC", 6379 => "Redis",
        8080 | 8000 => "HTTP (alt)", 8384 | 22000 | 21027 => "Syncthing", 11434 => "Ollama", 27036 | 27040 => "Steam", 41641 => "Tailscale", 51820 => "WireGuard", 53317 => "LocalSend",
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(target_endian = "little")]
    fn proc_net_lines() {
        let l = "   0: 0100007F:0277 00000000:0000 0A 00000000:00000000 00:00000000 00000000     0        0 12345 1 0 100 0";
        let (c, inode) = parse(l, "TCP").unwrap();
        assert_eq!((c.local.to_string().as_str(), c.local_port, c.state, inode), ("127.0.0.1", 631, "Listening", 12345));
        assert_eq!(c.exposure, Exposure::Local);
        let l = "   1: 00000000000000000000000000000000:0016 00000000000000000000000000000000:0000 0A 0:0 00:0 0 0 0 7 1";
        assert_eq!(parse(l, "TCP 6").unwrap().0.exposure, Exposure::Network);
        let l = "   1: 0501A8C0:C000 08080808:01BB 01 0:0 00:0 0 1000 0 7 1";
        let c = parse(l, "TCP").unwrap().0;
        assert_eq!((c.local.to_string().as_str(), c.exposure), ("192.168.1.5", Exposure::None));
    }

    #[test]
    fn finds_our_own_listener() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let all = list().unwrap();
        let c = all.iter().find(|c| c.local_port == port && c.state == "Listening").unwrap();
        assert_eq!(c.pid, Some(std::process::id() as i32));
    }
}
