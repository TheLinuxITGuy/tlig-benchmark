//! Watch this computer from a phone's browser. Off by default, read-only,
//! encrypted, and limited to paired devices on the local network or a VPN.

use crate::engine::{Shared, lock};
use crate::model::Snapshot;
use rustls::pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::net::{IpAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const PAIRING: Duration = Duration::from_secs(180);
const TRIES: u32 = 5;
const MAX_CLIENTS: usize = 16;
/// No 0/O or 1/I: the code is read off one screen and typed on another.
const ALPHABET: &[u8; 32] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Device {
    pub name: String,
    pub added: f64,
    /// SHA-256 of its key: this file alone can't be used to connect.
    hash: String,
}

struct Pairing {
    code: String,
    until: Instant,
    tries: u32,
}

#[derive(Default)]
struct State {
    pairing: Option<Pairing>,
    devices: Vec<Device>,
}

pub struct Remote {
    state: Arc<Mutex<State>>,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
    pub port: u16,
    /// Compare with what the browser shows to be sure nobody is in between.
    pub fingerprint: String,
}

fn random<const N: usize>() -> [u8; N] {
    let mut b = [0; N];
    getrandom::fill(&mut b).expect("system random numbers");
    b
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02x}")).collect()
}

/// Takes the same time wherever the first difference is.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0, |d, (x, y)| d | (x ^ y)) == 0
}

fn devices_path() -> std::path::PathBuf {
    crate::paths::config().join("paired-devices.json")
}

fn write_private(p: &std::path::Path, b: &[u8]) -> std::io::Result<()> {
    use std::os::unix::fs::OpenOptionsExt;
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d)?;
    }
    let tmp = p.with_extension("new");
    let _ = std::fs::remove_file(&tmp);
    std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp)?.write_all(b)?;
    std::fs::rename(tmp, p)
}

/// One certificate for good, so a phone only has to trust it once.
fn identity() -> Result<(Vec<u8>, Vec<u8>), String> {
    let (c, k) = (crate::paths::config().join("remote-cert.der"), crate::paths::config().join("remote-key.der"));
    if let (Ok(c), Ok(k)) = (std::fs::read(&c), std::fs::read(&k)) {
        return Ok((c, k));
    }
    let new = rcgen::generate_simple_self_signed(vec!["tlig-benchmark.local".to_owned()]).map_err(|e| e.to_string())?;
    let (cert, key) = (new.cert.der().to_vec(), new.signing_key.serialize_der());
    write_private(&k, &key).and_then(|_| write_private(&c, &cert)).map_err(|e| format!("Couldn't save the certificate: {e}"))?;
    Ok((cert, key))
}

fn allowed(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        // 100.64/10 is what Tailscale and similar VPNs use.
        IpAddr::V4(v) => v.is_loopback() || v.is_private() || v.is_link_local() || (v.octets()[0] == 100 && v.octets()[1] & 0xc0 == 64),
        IpAddr::V6(v) => v.is_loopback() || (v.segments()[0] & 0xfe00) == 0xfc00 || (v.segments()[0] & 0xffc0) == 0xfe80,
    }
}

impl Remote {
    pub fn start(shared: Arc<Shared>, port: u16) -> Result<Self, String> {
        let (cert, key) = identity()?;
        let devices = std::fs::read(devices_path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Self::serve(shared, port, cert, key, devices, true)
    }

    fn serve(shared: Arc<Shared>, port: u16, cert: Vec<u8>, key: Vec<u8>, devices: Vec<Device>, save: bool) -> Result<Self, String> {
        let fingerprint = Sha256::digest(&cert).iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(":");
        // ring builds everywhere without extra tools. It lacks post-quantum key exchange,
        // which doesn't matter for live readings on a local network.
        #[allow(deprecated)]
        let tls = rustls::ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_safe_default_protocol_versions()
            .and_then(|b| b.with_no_client_auth().with_single_cert(vec![cert.into()], PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key))))
            .map_err(|e| format!("Couldn't set up encryption: {e}"))?;
        let tls = Arc::new(tls);
        // "::" also takes IPv4 on Linux; machines with IPv6 off need the second try.
        let l = TcpListener::bind(("::", port)).or_else(|_| TcpListener::bind(("0.0.0.0", port))).map_err(|e| format!("Couldn't use port {port}: {e}"))?;
        let port = l.local_addr().map_or(port, |a| a.port());
        l.set_nonblocking(true).map_err(|e| e.to_string())?;
        let state = Arc::new(Mutex::new(State { devices, ..Default::default() }));
        let stop = Arc::new(AtomicBool::new(false));
        let (st, sp) = (state.clone(), stop.clone());
        let thread = std::thread::spawn(move || {
            let clients = Arc::new(AtomicUsize::new(0));
            while !sp.load(Relaxed) {
                let Ok((sock, from)) = l.accept() else {
                    std::thread::sleep(Duration::from_millis(50));
                    continue;
                };
                if !allowed(from.ip()) || clients.load(Relaxed) >= MAX_CLIENTS {
                    continue;
                }
                clients.fetch_add(1, Relaxed);
                let (tls, st, shared, clients, sp) = (tls.clone(), st.clone(), shared.clone(), clients.clone(), sp.clone());
                std::thread::spawn(move || {
                    let _ = client(sock, tls, &st, &shared, save, &sp);
                    clients.fetch_sub(1, Relaxed);
                });
            }
        });
        Ok(Self { state, stop, thread: Some(thread), port, fingerprint })
    }

    pub fn open_pairing(&self) -> String {
        let code: String = random::<6>().iter().map(|b| ALPHABET[(b % 32) as usize] as char).collect();
        lock(&self.state).pairing = Some(Pairing { code: code.clone(), until: Instant::now() + PAIRING, tries: 0 });
        code
    }
    /// (code, time left) while a phone can pair.
    pub fn pairing(&self) -> Option<(String, Duration)> {
        let s = lock(&self.state);
        let p = s.pairing.as_ref()?;
        let left = p.until.checked_duration_since(Instant::now())?;
        Some((p.code.clone(), left))
    }
    pub fn devices(&self) -> Vec<Device> {
        lock(&self.state).devices.clone()
    }
    pub fn forget(&self, d: &Device) {
        let mut s = lock(&self.state);
        s.devices.retain(|x| x != d);
        save_devices(&s.devices);
    }
}

fn save_devices(d: &[Device]) {
    if let Ok(b) = serde_json::to_vec_pretty(d) {
        let _ = write_private(&devices_path(), &b);
    }
}

impl Drop for Remote {
    fn drop(&mut self) {
        self.stop.store(true, Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn client(sock: TcpStream, tls: Arc<rustls::ServerConfig>, state: &Mutex<State>, shared: &Shared, save: bool, stop: &AtomicBool) -> std::io::Result<()> {
    sock.set_nonblocking(false)?;
    sock.set_read_timeout(Some(Duration::from_secs(10)))?;
    sock.set_write_timeout(Some(Duration::from_secs(10)))?;
    let conn = rustls::ServerConnection::new(tls).map_err(std::io::Error::other)?;
    let mut s = rustls::StreamOwned::new(conn, sock);
    let start = Instant::now();
    // Phones keep one connection open and ask again every second or two.
    while !stop.load(Relaxed) && start.elapsed() < Duration::from_secs(600) {
        let Some(req) = Request::read(&mut s)? else { break };
        let (status, kind, extra, body) = respond(&req, state, shared, save);
        write!(
            s,
            "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nContent-Security-Policy: default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; connect-src 'self'; form-action 'none'; frame-ancestors 'none'\r\n{extra}\r\n",
            body.len()
        )?;
        s.write_all(&body)?;
        s.flush()?;
    }
    s.conn.send_close_notify();
    let _ = s.flush();
    Ok(())
}

struct Request {
    method: String,
    path: String,
    cookie: String,
    agent: String,
    body: Vec<u8>,
}

impl Request {
    fn read(s: &mut impl Read) -> std::io::Result<Option<Self>> {
        let bad = || std::io::Error::other("bad request");
        let started = Instant::now();
        let mut b = vec![];
        let mut chunk = [0; 2048];
        let end = loop {
            if let Some(i) = b.windows(4).position(|w| w == b"\r\n\r\n") {
                break i;
            }
            if b.len() > 16 << 10 || started.elapsed() > Duration::from_secs(20) {
                return Err(bad());
            }
            match s.read(&mut chunk)? {
                0 if b.is_empty() => return Ok(None),
                0 => return Err(bad()),
                n => b.extend(&chunk[..n]),
            }
        };
        let head = String::from_utf8_lossy(&b[..end]).into_owned();
        let mut lines = head.split("\r\n");
        let mut first = lines.next().unwrap_or("").split(' ');
        let mut r = Request { method: first.next().unwrap_or("").into(), path: first.next().unwrap_or("").into(), cookie: String::new(), agent: String::new(), body: vec![] };
        let mut len = 0usize;
        for l in lines {
            let Some((k, v)) = l.split_once(':') else { continue };
            match k.to_ascii_lowercase().as_str() {
                "content-length" => len = v.trim().parse().map_err(|_| bad())?,
                "transfer-encoding" => return Err(bad()),
                "cookie" => r.cookie = v.trim().into(),
                "user-agent" => r.agent = v.trim().into(),
                _ => {}
            }
        }
        if len > 4096 {
            return Err(bad());
        }
        r.body = b[end + 4..].to_vec();
        while r.body.len() < len {
            match s.read(&mut chunk)? {
                0 => return Err(bad()),
                n => r.body.extend(&chunk[..n]),
            }
        }
        r.body.truncate(len);
        Ok(Some(r))
    }
}

type Response = (&'static str, &'static str, String, Vec<u8>);

fn respond(r: &Request, state: &Mutex<State>, shared: &Shared, save: bool) -> Response {
    let json = |status, extra: String, v: serde_json::Value| (status, "application/json", extra, v.to_string().into_bytes());
    let err = |status, m: &str| json(status, String::new(), serde_json::json!({ "error": m }));
    match (r.method.as_str(), r.path.as_str()) {
        ("GET", "/") => ("200 OK", "text/html; charset=utf-8", String::new(), include_bytes!("../assets/remote.html").to_vec()),
        ("GET", "/api/now") => {
            if !paired(r, state) {
                return err("401 Unauthorized", "pair");
            }
            match shared.latest() {
                Some(s) => json("200 OK", String::new(), summary(&s)),
                None => err("503 Service Unavailable", "No readings yet."),
            }
        }
        ("POST", "/api/pair") => {
            let code = serde_json::from_slice::<serde_json::Value>(&r.body).ok().and_then(|v| Some(v["code"].as_str()?.trim().to_uppercase())).unwrap_or_default();
            let mut s = lock(state);
            let Some(p) = s.pairing.as_mut().filter(|p| p.until > Instant::now()) else {
                return err("403 Forbidden", "Pairing is closed. Open it again on the computer.");
            };
            if !same(code.as_bytes(), p.code.as_bytes()) {
                p.tries += 1;
                if p.tries >= TRIES {
                    s.pairing = None;
                    return err("403 Forbidden", "Too many wrong codes. Open pairing again on the computer.");
                }
                return err("403 Forbidden", "That code isn't right.");
            }
            s.pairing = None; // One code pairs one phone.
            let key = hex(&random::<32>());
            s.devices.push(Device { name: device_name(&r.agent), added: crate::fmt::now(), hash: hex(&Sha256::digest(&key)) });
            if save {
                save_devices(&s.devices);
            }
            json("200 OK", format!("Set-Cookie: tlig={key}; Max-Age=31536000; Path=/; Secure; HttpOnly; SameSite=Strict\r\n"), serde_json::json!({ "ok": true }))
        }
        _ => err("404 Not Found", "Not found."),
    }
}

fn paired(r: &Request, state: &Mutex<State>) -> bool {
    let Some(key) = r.cookie.split(';').find_map(|c| c.trim().strip_prefix("tlig=")) else { return false };
    let h = hex(&Sha256::digest(key));
    lock(state).devices.iter().any(|d| same(d.hash.as_bytes(), h.as_bytes()))
}

fn device_name(agent: &str) -> String {
    ["iPhone", "iPad", "Android", "Windows", "Mac", "Linux"].iter().find(|n| agent.contains(**n)).map_or("Browser", |n| n).to_owned()
}

/// Only what the phone shows. No command lines, users or addresses.
fn summary(s: &Snapshot) -> serde_json::Value {
    serde_json::json!({
        "t": s.t,
        "cpu": { "usage": s.cpu.usage, "kernel": s.cpu.kernel, "mhz": s.cpu.mhz, "cores": s.cpu.cores.iter().map(|c| c.usage.round()).collect::<Vec<_>>(), "processes": s.cpu.processes, "uptime": s.cpu.uptime },
        "memory": { "used": s.mem.used, "total": s.mem.total, "cached": s.mem.cached, "swap": s.mem.swap_used },
        "disk": { "busy": s.disk_busy(), "read": s.disk_read(), "write": s.disk_write() },
        "net": { "rx": s.net_rx(), "tx": s.net_tx() },
        "gpus": s.gpus.iter().map(|g| serde_json::json!({ "name": g.name, "busy": g.busy.get(), "temp": g.temp })).collect::<Vec<_>>(),
        "watts": s.watts(), "temp": s.hotspot(), "thermal": s.thermal_state(),
        "top": s.top_by_cpu(8).iter().map(|p| serde_json::json!({ "name": p.facts.name, "cpu": p.cpu, "mem": p.mem })).collect::<Vec<_>>(),
    })
}

/// Addresses a phone could use, best first.
pub fn addresses() -> Vec<IpAddr> {
    let mut v = vec![];
    if let Ok(j) = crate::linux::run("ip", &["-j", "addr", "show", "up"])
        && let Ok(serde_json::Value::Array(links)) = serde_json::from_str(&j)
    {
        for l in links {
            let name = l["ifname"].as_str().unwrap_or("").to_owned();
            if name == "lo" || name.starts_with("veth") || name.starts_with("docker") || name.starts_with("br-") {
                continue;
            }
            for a in l["addr_info"].as_array().into_iter().flatten().filter(|a| a["family"] == "inet") {
                if let Some(ip) = a["local"].as_str().and_then(|i| i.parse::<IpAddr>().ok()).filter(|i| allowed(*i)) {
                    v.push((!std::path::Path::new(&format!("/sys/class/net/{name}/device")).exists(), ip));
                }
            }
        }
    }
    v.sort();
    v.into_iter().map(|x| x.1).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn req(method: &str, path: &str, cookie: &str, body: &str) -> Request {
        Request { method: method.into(), path: path.into(), cookie: cookie.into(), agent: "iPhone".into(), body: body.into() }
    }

    fn remote() -> (Remote, Arc<Shared>) {
        let shared = Arc::new(Shared::default());
        shared.publish(Snapshot { t: 5.0, ..Default::default() });
        let id = rcgen::generate_simple_self_signed(vec!["x".to_owned()]).unwrap();
        (Remote::serve(shared.clone(), 0, id.cert.der().to_vec(), id.signing_key.serialize_der(), vec![], false).unwrap(), shared)
    }

    #[test]
    fn pairing_rules() {
        let (r, sh) = remote();
        let go = |q: Request| respond(&q, &r.state, &sh, false);
        assert!(go(req("GET", "/api/now", "", "")).0.starts_with("401"));
        assert!(go(req("POST", "/api/pair", "", r#"{"code":"AAAAAA"}"#)).0.starts_with("403"), "closed until opened");
        let code = r.open_pairing();
        assert_eq!(code.len(), 6);
        let ok = go(req("POST", "/api/pair", "", &format!(r#"{{"code":"{}"}}"#, code.to_lowercase())));
        assert!(ok.0.starts_with("200"));
        let cookie = ok.2.split(' ').nth(1).unwrap().trim_end_matches(';').to_owned();
        assert!(go(req("GET", "/api/now", &cookie, "")).0.starts_with("200"));
        assert!(go(req("GET", "/api/now", "tlig=wrong", "")).0.starts_with("401"));
        assert!(go(req("POST", "/api/pair", "", &format!(r#"{{"code":"{code}"}}"#))).0.starts_with("403"), "a code works once");
        lock(&r.state).devices.clear();
        assert!(go(req("GET", "/api/now", &cookie, "")).0.starts_with("401"), "forgotten devices are out");
        let code = r.open_pairing();
        for _ in 0..TRIES {
            assert!(go(req("POST", "/api/pair", "", r#"{"code":"000000"}"#)).0.starts_with("403"));
        }
        assert!(go(req("POST", "/api/pair", "", &format!(r#"{{"code":"{code}"}}"#))).0.starts_with("403"), "guessing closes pairing");
    }

    #[test]
    fn only_nearby_addresses() {
        for ip in ["192.168.1.2", "10.0.0.1", "127.0.0.1", "100.100.1.1", "fe80::1", "fd00::1", "::ffff:192.168.0.9"] {
            assert!(allowed(ip.parse().unwrap()), "{ip}");
        }
        for ip in ["8.8.8.8", "100.128.0.1", "2001:4860::1", "::ffff:8.8.8.8"] {
            assert!(!allowed(ip.parse().unwrap()), "{ip}");
        }
    }

    #[test]
    fn serves_over_tls() {
        let (r, _sh) = remote();
        let url = format!("https://127.0.0.1:{}/", r.port);
        let out = std::process::Command::new("curl").args(["-sk", "-m", "5", "-w", "%{http_code}", &url, &format!("{url}api/now")]).output();
        if let Ok(o) = out {
            let s = String::from_utf8_lossy(&o.stdout);
            assert!(s.contains("<title>TLIG Benchmark</title>") && s.contains("200") && s.ends_with("401"), "{s}");
        }
        // Plain HTTP gets nothing back.
        let mut t = TcpStream::connect(("127.0.0.1", r.port)).unwrap();
        t.write_all(b"GET / HTTP/1.1\r\n\r\n").unwrap();
        t.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let mut b = vec![];
        let _ = t.read_to_end(&mut b);
        assert!(!String::from_utf8_lossy(&b).contains("HTTP/1.1"));
    }
}
