//! Processes, and safe ways to act on them.

use super::netdiag;
use crate::model::*;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::sync::Arc;
use std::time::{Duration, Instant};

struct Known {
    start: u64,
    facts: Arc<ProcFacts>,
    settled: bool,
    ticks: u64,
    io: Option<(u64, u64)>,
    gpu_ns: Option<u64>,
    /// File descriptors open on a GPU.
    drm: Vec<i32>,
    fds_readable: bool,
    net: u64,
}

pub struct ProcSampler {
    known: HashMap<i32, Known>,
    users: HashMap<u32, String>,
    sockets: HashMap<u32, (u64, i32)>,
    owners: HashMap<u32, i32>,
    scanned: Option<Instant>,
    netdiag_ok: bool,
    hz: f64,
    page: u64,
}

pub fn user_name(uid: u32) -> String {
    let mut buf = vec![0i8 as libc::c_char; 4096];
    unsafe {
        let mut pw: libc::passwd = std::mem::zeroed();
        let mut res = std::ptr::null_mut();
        if libc::getpwuid_r(uid, &mut pw, buf.as_mut_ptr(), buf.len(), &mut res) == 0 && !res.is_null() {
            return std::ffi::CStr::from_ptr(pw.pw_name).to_string_lossy().into_owned();
        }
    }
    uid.to_string()
}

pub struct Stat {
    pub name: String,
    pub state: char,
    pub ppid: i32,
    pub flags: u64,
    pub faults: u64,
    pub ticks: u64,
    pub nice: i32,
    pub threads: u32,
    pub start: u64,
    pub rss_pages: u64,
}

/// The name sits in brackets and may itself contain spaces and brackets.
pub fn parse_stat(s: &str) -> Option<Stat> {
    let (open, close) = (s.find('(')?, s.rfind(')')?);
    let f: Vec<&str> = s.get(close + 2..)?.split_whitespace().collect();
    let n = |i: usize| f.get(i).and_then(|v| v.parse::<i64>().ok());
    Some(Stat {
        name: s[open + 1..close].to_owned(),
        state: f.first()?.chars().next()?,
        ppid: n(1)? as i32,
        flags: n(6)? as u64,
        faults: n(7)? as u64 + n(9)? as u64,
        ticks: n(11)? as u64 + n(12)? as u64,
        nice: n(16)? as i32,
        threads: n(17)? as u32,
        start: n(19)? as u64,
        rss_pages: n(21)?.max(0) as u64,
    })
}

pub fn stat(pid: i32) -> Option<Stat> {
    parse_stat(&fs::read_to_string(format!("/proc/{pid}/stat")).ok()?)
}

fn facts(pid: i32, st: &Stat, uid: u32, users: &mut HashMap<u32, String>) -> ProcFacts {
    const PF_KTHREAD: u64 = 0x0020_0000;
    let kernel = st.flags & PF_KTHREAD != 0;
    let raw = fs::read(format!("/proc/{pid}/cmdline")).unwrap_or_default();
    let args: Vec<String> = raw.split(|b| *b == 0).filter(|a| !a.is_empty()).map(|a| String::from_utf8_lossy(a).into_owned()).collect();
    let mut name = st.name.clone();
    // The kernel cuts names at 15 characters; the command line has the rest.
    if name.len() >= 15 && let Some(full) = args.first().and_then(|a| a.rsplit('/').next()).filter(|a| a.starts_with(&name)) {
        name = full.split(' ').next().unwrap_or(full).to_owned();
    }
    let exe = fs::read_link(format!("/proc/{pid}/exe")).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    ProcFacts {
        name,
        cmdline: args.join(" "),
        exe,
        user: users.entry(uid).or_insert_with(|| user_name(uid)).clone(),
        uid,
        kernel,
        app: fs::read_to_string(format!("/proc/{pid}/cgroup")).ok().and_then(|c| app_scope(&c)),
    }
}

/// Desktops put each launched app in its own systemd scope under app.slice.
fn app_scope(cgroup: &str) -> Option<String> {
    let (_, rest) = cgroup.lines().find(|l| l.starts_with("0::"))?.split_once("/app.slice/")?;
    let unit = rest.split('/').find(|p| p.ends_with(".scope") || (p.starts_with("app-") && p.ends_with(".service")))?;
    (unit.starts_with("app-") && !unit.contains("autostart")).then(|| unit.to_owned())
}

impl ProcSampler {
    pub fn new() -> Self {
        let (hz, page) = unsafe { (libc::sysconf(libc::_SC_CLK_TCK), libc::sysconf(libc::_SC_PAGESIZE)) };
        Self {
            known: HashMap::new(),
            users: HashMap::new(),
            sockets: HashMap::new(),
            owners: HashMap::new(),
            scanned: None,
            netdiag_ok: false,
            hz: hz.max(1) as f64,
            page: page.max(1) as u64,
        }
    }

    pub fn sample(&mut self, dt: Option<f32>, total_ticks: u64) -> Vec<Proc> {
        let scan = self.scanned.is_none_or(|s| s.elapsed() > Duration::from_secs(3));
        if scan {
            self.scanned = Some(Instant::now());
            self.owners.clear();
        }
        let mut out = Vec::with_capacity(self.known.len() + 16);
        let mut seen = HashSet::new();
        for e in fs::read_dir("/proc").into_iter().flatten().flatten() {
            let Some(pid) = e.file_name().to_str().and_then(|n| n.parse::<i32>().ok()) else { continue };
            let Some(st) = stat(pid) else { continue };
            seen.insert(pid);
            let fresh = self.known.get(&pid).is_none_or(|k| k.start != st.start);
            if fresh {
                self.known.insert(
                    pid,
                    Known { start: st.start, facts: Arc::default(), settled: false, ticks: st.ticks, io: None, gpu_ns: None, drm: vec![], fds_readable: false, net: 0 },
                );
            }
            let k = self.known.get_mut(&pid).unwrap();
            if !k.settled {
                // Read twice: a new process often changes its name and group right after starting.
                let uid = e.metadata().map(|m| m.uid()).unwrap_or(0);
                k.facts = Arc::new(facts(pid, &st, uid, &mut self.users));
                k.settled = !fresh;
            }
            if (scan || fresh) && !k.facts.kernel {
                k.drm.clear();
                let rd = fs::read_dir(format!("/proc/{pid}/fd"));
                k.fds_readable = rd.is_ok();
                for f in rd.into_iter().flatten().flatten() {
                    let Ok(t) = fs::read_link(f.path()) else { continue };
                    let t = t.to_string_lossy();
                    if let Some(i) = t.strip_prefix("socket:[").and_then(|t| t.strip_suffix(']')?.parse().ok()) {
                        self.owners.insert(i, pid);
                    } else if t.starts_with("/dev/dri/")
                        && let Some(fd) = f.file_name().to_str().and_then(|n| n.parse().ok())
                    {
                        k.drm.push(fd);
                    }
                }
            }
            let mut p = Proc {
                pid,
                ppid: st.ppid,
                start: st.start,
                facts: k.facts.clone(),
                state: st.state,
                mem: st.rss_pages * self.page,
                threads: st.threads,
                nice: st.nice,
                cpu_time: st.ticks as f64 / self.hz,
                faults: st.faults,
                ..Default::default()
            };
            if dt.is_some() && total_ticks > 0 {
                p.cpu = (st.ticks.saturating_sub(k.ticks) as f32 / total_ticks as f32 * 100.0).min(100.0);
            }
            k.ticks = st.ticks;
            if k.facts.kernel {
                out.push(p);
                continue;
            }
            match fs::read_to_string(format!("/proc/{pid}/io")) {
                Ok(s) => {
                    let g = |key: &str| s.lines().find_map(|l| l.strip_prefix(key)?.trim().parse::<u64>().ok()).unwrap_or(0);
                    let cur = (g("read_bytes:"), g("write_bytes:"));
                    (p.read_bps, p.write_bps) = match (k.io, dt) {
                        (Some(o), Some(dt)) => (Reading::Ok(cur.0.saturating_sub(o.0) as f32 / dt), Reading::Ok(cur.1.saturating_sub(o.1) as f32 / dt)),
                        _ => (Reading::Pending, Reading::Pending),
                    };
                    k.io = Some(cur);
                }
                Err(_) => {
                    let why = Reading::Denied(format!("/proc/{pid}/io"));
                    (p.read_bps, p.write_bps) = (why.clone(), why);
                }
            }
            p.gpu = if !k.fds_readable {
                Reading::Denied(format!("/proc/{pid}/fdinfo"))
            } else {
                let ns = gpu_ns(pid, &k.drm);
                let r = match (k.gpu_ns, ns, dt) {
                    (_, None, _) => Reading::Unsupported,
                    (Some(a), Some(b), Some(dt)) => Reading::Ok((b.saturating_sub(a) as f32 / (dt * 1e9) * 100.0).clamp(0.0, 100.0)),
                    _ => Reading::Pending,
                };
                k.gpu_ns = ns;
                r
            };
            k.net = 0;
            out.push(p);
        }
        self.known.retain(|pid, _| seen.contains(pid));
        self.sample_net(&mut out, dt);
        out
    }

    /// Charges each TCP connection's traffic to the process that owns it.
    fn sample_net(&mut self, procs: &mut [Proc], dt: Option<f32>) {
        let Some(socks) = netdiag::tcp_bytes() else {
            self.netdiag_ok = false;
            return;
        };
        let first = !self.netdiag_ok;
        self.netdiag_ok = true;
        let mut now = HashMap::with_capacity(socks.len());
        for (inode, total) in socks {
            let Some(&pid) = self.owners.get(&inode) else { continue };
            // A connection first seen now has no earlier total to compare with.
            let before = self.sockets.get(&inode).map_or(total, |s| s.0);
            if let Some(k) = self.known.get_mut(&pid) {
                k.net += total.saturating_sub(before);
            }
            now.insert(inode, (total, pid));
        }
        self.sockets = now;
        for p in procs.iter_mut().filter(|p| !p.facts.kernel) {
            let Some(k) = self.known.get(&p.pid) else { continue };
            p.net_bps = match dt {
                _ if !k.fds_readable => Reading::Denied(format!("/proc/{}/fd", p.pid)),
                Some(dt) if !first => Reading::Ok(k.net as f32 / dt),
                _ => Reading::Pending,
            };
        }
    }
}

/// Engine time from the kernel's DRM fdinfo. One GPU client can be open
/// through several descriptors, so clients are counted once.
fn gpu_ns(pid: i32, fds: &[i32]) -> Option<u64> {
    let mut clients: HashMap<String, u64> = HashMap::new();
    for fd in fds {
        let Ok(s) = fs::read_to_string(format!("/proc/{pid}/fdinfo/{fd}")) else { continue };
        let (mut id, mut ns, mut any) = (String::new(), 0u64, false);
        for l in s.lines() {
            if let Some(v) = l.strip_prefix("drm-client-id:") {
                id = v.trim().into();
            } else if l.starts_with("drm-engine-")
                && !l.starts_with("drm-engine-capacity")
                && let Some(n) = l.split_once(':').and_then(|(_, v)| v.split_whitespace().next()?.parse::<u64>().ok())
            {
                any = true;
                ns += n;
            }
        }
        if any {
            clients.insert(id, ns);
        }
    }
    (!clients.is_empty()).then(|| clients.values().sum())
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    End,
    Kill,
    Suspend,
    Resume,
}

fn os_err(what: &str) -> String {
    let e = std::io::Error::last_os_error();
    match e.raw_os_error() {
        Some(libc::EPERM) | Some(libc::EACCES) => format!("{what}: permission denied. This process belongs to another user."),
        Some(libc::ESRCH) => "The process has already ended.".into(),
        _ => format!("{what}: {e}"),
    }
}

/// Signals exactly this process. The pidfd pins the process first, then the
/// start time is checked, so a recycled PID can never be hit by mistake.
pub fn act(id: ProcId, action: Action) -> Result<(), String> {
    let sig = match action {
        Action::End => libc::SIGTERM,
        Action::Kill => libc::SIGKILL,
        Action::Suspend => libc::SIGSTOP,
        Action::Resume => libc::SIGCONT,
    };
    unsafe {
        let fd = libc::syscall(libc::SYS_pidfd_open, id.pid, 0) as i32;
        if fd < 0 {
            return Err(os_err("Couldn't open the process"));
        }
        let same = stat(id.pid).is_some_and(|s| s.start == id.start);
        let r = if same {
            let ok = libc::syscall(libc::SYS_pidfd_send_signal, fd, sig, std::ptr::null::<libc::siginfo_t>(), 0) == 0;
            if ok { Ok(()) } else { Err(os_err("Couldn't signal the process")) }
        } else {
            Err("The process has already ended.".into())
        };
        libc::close(fd);
        r
    }
}

fn same(id: ProcId) -> Result<(), String> {
    if stat(id.pid).is_some_and(|s| s.start == id.start) { Ok(()) } else { Err("The process has already ended.".into()) }
}

pub fn set_nice(id: ProcId, nice: i32) -> Result<(), String> {
    same(id)?;
    if unsafe { libc::setpriority(libc::PRIO_PROCESS, id.pid as libc::id_t, nice) } == 0 {
        Ok(())
    } else {
        match std::io::Error::last_os_error().raw_os_error() {
            Some(libc::EACCES) | Some(libc::EPERM) => Err("Raising priority needs administrator rights.".into()),
            _ => Err(os_err("Couldn't change the priority")),
        }
    }
}

pub fn affinity(pid: i32) -> Vec<usize> {
    super::read(format!("/proc/{pid}/status"))
        .and_then(|s| s.lines().find_map(|l| l.strip_prefix("Cpus_allowed_list:").map(super::cpu_list)))
        .unwrap_or_default()
}

pub fn set_affinity(id: ProcId, cpus: &[usize]) -> Result<(), String> {
    same(id)?;
    if cpus.is_empty() {
        return Err("Pick at least one processor.".into());
    }
    unsafe {
        let mut set: libc::cpu_set_t = std::mem::zeroed();
        for c in cpus.iter().filter(|c| **c < libc::CPU_SETSIZE as usize) {
            libc::CPU_SET(*c, &mut set);
        }
        // Every thread has its own mask.
        let mut any = false;
        for t in super::dir(format!("/proc/{}/task", id.pid)) {
            if let Ok(tid) = super::file_name(&t).parse::<i32>() {
                any |= libc::sched_setaffinity(tid, size_of::<libc::cpu_set_t>(), &set) == 0;
            }
        }
        if any { Ok(()) } else { Err(os_err("Couldn't change the processors")) }
    }
}

#[derive(Clone, Debug, Default)]
pub struct OpenFile {
    pub path: String,
    pub mode: &'static str,
    pub pos: u64,
}

/// Files this process has open right now.
pub fn open_files(pid: i32) -> Result<Vec<OpenFile>, String> {
    let rd = fs::read_dir(format!("/proc/{pid}/fd")).map_err(|e| match e.kind() {
        std::io::ErrorKind::PermissionDenied => "This process belongs to another user, so Linux hides its files.".to_owned(),
        _ => "The process has ended.".to_owned(),
    })?;
    let mut v = vec![];
    for f in rd.flatten() {
        let Ok(t) = fs::read_link(f.path()) else { continue };
        let path = t.to_string_lossy().into_owned();
        if !path.starts_with('/') || path.starts_with("/dev/") || path.starts_with("/memfd:") || path.starts_with("/proc/") {
            continue;
        }
        let info = fs::read_to_string(format!("/proc/{pid}/fdinfo/{}", f.file_name().to_string_lossy())).unwrap_or_default();
        let get = |k: &str| info.lines().find_map(|l| l.strip_prefix(k).map(str::trim));
        let flags = get("flags:").and_then(|x| u32::from_str_radix(x, 8).ok()).unwrap_or(0);
        v.push(OpenFile {
            path,
            mode: ["read", "write", "read + write", "?"][(flags & 3) as usize],
            pos: get("pos:").and_then(|x| x.parse().ok()).unwrap_or(0),
        });
    }
    v.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stat_with_awkward_name() {
        let s = "42 (a) b (c)) S 1 42 42 0 -1 4194304 10 0 2 0 7 3 0 0 20 5 4 0 9999 1000 25 18446744073709551615";
        let p = parse_stat(s).unwrap();
        assert_eq!((p.name.as_str(), p.state, p.ppid), ("a) b (c)", 'S', 1));
        assert_eq!((p.faults, p.ticks, p.nice, p.threads, p.start, p.rss_pages), (12, 10, 5, 4, 9999, 25));
    }

    #[test]
    fn app_scopes() {
        let c = "0::/user.slice/user-1000.slice/user@1000.service/app.slice/app-graphical.slice/app-Hyprland-foot-96.scope\n";
        assert_eq!(app_scope(c).as_deref(), Some("app-Hyprland-foot-96.scope"));
        assert_eq!(app_scope("0::/system.slice/sshd.service\n"), None);
    }

    #[test]
    fn never_signals_a_recycled_pid() {
        let mut c = std::process::Command::new("sleep").arg("30").spawn().unwrap();
        let pid = c.id() as i32;
        let start = stat(pid).unwrap().start;
        assert!(act(ProcId { pid, start: start + 1 }, Action::Kill).is_err());
        assert!(c.try_wait().unwrap().is_none(), "still running");
        act(ProcId { pid, start }, Action::Suspend).unwrap();
        act(ProcId { pid, start }, Action::Resume).unwrap();
        set_nice(ProcId { pid, start }, 5).unwrap();
        set_affinity(ProcId { pid, start }, &[0]).unwrap();
        assert_eq!(affinity(pid), [0]);
        act(ProcId { pid, start }, Action::End).unwrap();
        c.wait().unwrap();
        assert!(act(ProcId { pid, start }, Action::Kill).is_err());
    }
}
