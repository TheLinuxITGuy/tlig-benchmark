//! Who is logged in.

use super::run;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Session {
    pub id: String,
    pub user: String,
    pub uid: u32,
    pub seat: String,
    pub tty: String,
    pub class: String,
    pub remote: String,
    pub kind: String,
    pub since: String,
    pub current: bool,
}

pub fn list() -> Result<Vec<Session>, String> {
    let Ok(out) = run("loginctl", &["list-sessions", "--json=short", "--no-pager"]) else {
        // No logind (or elogind): fall back to utmp.
        return Ok(run("who", &[])?
            .lines()
            .map(|l| {
                let f: Vec<&str> = l.split_whitespace().collect();
                let g = |i: usize| f.get(i).unwrap_or(&"").to_string();
                Session { user: g(0), tty: g(1), since: format!("{} {}", g(2), g(3)), remote: g(4).trim_matches(['(', ')']).into(), ..Default::default() }
            })
            .collect());
    };
    let v: Vec<serde_json::Value> = serde_json::from_str(&out).map_err(|e| format!("loginctl: {e}"))?;
    let me = std::env::var("XDG_SESSION_ID").unwrap_or_default();
    Ok(v.iter()
        .map(|s| {
            let g = |k: &str| match &s[k] {
                serde_json::Value::String(s) => s.clone(),
                serde_json::Value::Number(n) => n.to_string(),
                _ => String::new(),
            };
            let id = g("session");
            let p = run("loginctl", &["show-session", "-p", "Type", "-p", "RemoteHost", "-p", "Timestamp", "--", &id]).unwrap_or_default();
            let prop = |k: &str| p.lines().find_map(|l| l.strip_prefix(k)?.strip_prefix('=')).unwrap_or("").to_owned();
            Session {
                user: g("user"),
                uid: s["uid"].as_u64().unwrap_or(0) as u32,
                seat: g("seat"),
                tty: g("tty"),
                class: g("class"),
                kind: prop("Type"),
                remote: prop("RemoteHost"),
                since: prop("Timestamp"),
                current: id == me,
                id,
            }
        })
        .filter(|s| !s.class.starts_with("manager"))
        .collect())
}

pub fn sign_out(s: &Session) -> Result<(), String> {
    run("loginctl", &["terminate-session", "--", &s.id]).map(|_| ())
}

pub fn lock(s: &Session) -> Result<(), String> {
    run("loginctl", &["lock-session", "--", &s.id]).map(|_| ())
}
