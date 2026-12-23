//! Per-connection TCP byte counts from the kernel's sock_diag netlink
//! interface, the same source `ss` uses. Works without root.

const SOCK_DIAG_BY_FAMILY: u16 = 20;
const INET_DIAG_INFO: u16 = 2;
/// Offsets inside struct tcp_info.
const BYTES_ACKED: usize = 120;
const BYTES_RECEIVED: usize = 128;

/// (socket inode, bytes sent + received) for every TCP connection.
pub fn tcp_bytes() -> Option<Vec<(u32, u64)>> {
    let mut out = vec![];
    unsafe {
        let fd = libc::socket(libc::AF_NETLINK, libc::SOCK_DGRAM | libc::SOCK_CLOEXEC, libc::NETLINK_SOCK_DIAG);
        if fd < 0 {
            return None;
        }
        let tv = libc::timeval { tv_sec: 1, tv_usec: 0 };
        libc::setsockopt(fd, libc::SOL_SOCKET, libc::SO_RCVTIMEO, (&raw const tv).cast(), size_of_val(&tv) as u32);
        let ok = [libc::AF_INET, libc::AF_INET6].iter().all(|f| dump(fd, *f as u8, &mut out));
        libc::close(fd);
        ok.then_some(out)
    }
}

unsafe fn dump(fd: i32, family: u8, out: &mut Vec<(u32, u64)>) -> bool {
    // nlmsghdr (16) + inet_diag_req_v2 (56)
    let mut req = [0u8; 72];
    req[0..4].copy_from_slice(&72u32.to_ne_bytes());
    req[4..6].copy_from_slice(&SOCK_DIAG_BY_FAMILY.to_ne_bytes());
    req[6..8].copy_from_slice(&((libc::NLM_F_REQUEST | libc::NLM_F_DUMP) as u16).to_ne_bytes());
    req[8..12].copy_from_slice(&1u32.to_ne_bytes());
    req[16] = family;
    req[17] = libc::IPPROTO_TCP as u8;
    req[18] = 1 << (INET_DIAG_INFO - 1);
    // Every state except LISTEN (10) and TIME_WAIT (6), which carry no traffic.
    req[20..24].copy_from_slice(&(0xfffu32 & !(1 << 10) & !(1 << 6)).to_ne_bytes());
    if unsafe { libc::send(fd, req.as_ptr().cast(), req.len(), 0) } < 0 {
        return false;
    }
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = unsafe { libc::recv(fd, buf.as_mut_ptr().cast(), buf.len(), 0) };
        if n <= 0 {
            return false;
        }
        match parse(&buf[..n as usize], out) {
            Some(true) => return true,
            Some(false) => {}
            None => return false,
        }
    }
}

fn u16_at(b: &[u8], i: usize) -> Option<u16> {
    Some(u16::from_ne_bytes(b.get(i..i + 2)?.try_into().ok()?))
}
fn u32_at(b: &[u8], i: usize) -> Option<u32> {
    Some(u32::from_ne_bytes(b.get(i..i + 4)?.try_into().ok()?))
}
fn u64_at(b: &[u8], i: usize) -> Option<u64> {
    Some(u64::from_ne_bytes(b.get(i..i + 8)?.try_into().ok()?))
}

/// Some(true) when the dump is finished, None on an error message.
fn parse(mut b: &[u8], out: &mut Vec<(u32, u64)>) -> Option<bool> {
    while b.len() >= 16 {
        let len = u32_at(b, 0)? as usize;
        if len < 16 || len > b.len() {
            return None;
        }
        match u16_at(b, 4)? as i32 {
            libc::NLMSG_DONE => return Some(true),
            libc::NLMSG_ERROR => return None,
            _ => {}
        }
        let msg = &b[16..len];
        // inet_diag_msg is 72 bytes with the inode last, then attributes.
        if let Some(inode) = u32_at(msg, 68) {
            let mut a = msg.get(72..).unwrap_or(&[]);
            while a.len() >= 4 {
                let alen = u16_at(a, 0)? as usize;
                if alen < 4 || alen > a.len() {
                    break;
                }
                if u16_at(a, 2)? == INET_DIAG_INFO
                    && let (Some(tx), Some(rx)) = (u64_at(&a[4..alen], BYTES_ACKED), u64_at(&a[4..alen], BYTES_RECEIVED))
                {
                    out.push((inode, tx + rx));
                }
                a = a.get((alen + 3) & !3..).unwrap_or(&[]);
            }
        }
        b = b.get((len + 3) & !3..).unwrap_or(&[]);
    }
    Some(false)
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::os::fd::AsRawFd;

    #[test]
    fn counts_a_real_connection() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let mut a = std::net::TcpStream::connect(l.local_addr().unwrap()).unwrap();
        let (mut b, _) = l.accept().unwrap();
        a.write_all(&[7; 50_000]).unwrap();
        b.read_exact(&mut vec![0; 50_000]).unwrap();
        let link = std::fs::read_link(format!("/proc/self/fd/{}", b.as_raw_fd())).unwrap();
        let inode: u32 = link.to_string_lossy().trim_matches(|c: char| !c.is_ascii_digit()).parse().unwrap();
        let all = super::tcp_bytes().expect("sock_diag");
        let got = all.iter().find(|s| s.0 == inode).expect("our socket").1;
        assert_eq!(got, 50_000);
    }
}
