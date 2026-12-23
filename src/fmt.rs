//! Turning numbers into text.

pub fn bytes(b: u64) -> String {
    let b = b as f64;
    const U: [&str; 6] = ["B", "KB", "MB", "GB", "TB", "PB"];
    let mut v = b;
    let mut i = 0;
    while v >= 1000.0 && i < U.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    match i {
        0 => format!("{v:.0} B"),
        1 => format!("{v:.0} KB"),
        2 => format!("{v:.1} MB"),
        _ => format!("{v:.2} {}", U[i]),
    }
}

pub fn rate(bps: f32, bits: bool) -> String {
    if !bits {
        return format!("{}/s", bytes(bps.max(0.0) as u64));
    }
    let v = bps.max(0.0) as f64 * 8.0;
    if v < 1e3 {
        format!("{v:.0} bit/s")
    } else if v < 1e6 {
        format!("{:.0} kbit/s", v / 1e3)
    } else if v < 1e9 {
        format!("{:.1} Mbit/s", v / 1e6)
    } else {
        format!("{:.2} Gbit/s", v / 1e9)
    }
}

pub fn pct(v: f32) -> String {
    format!("{v:.1}%")
}

pub fn opt<T>(v: Option<T>, f: impl FnOnce(T) -> String) -> String {
    v.map_or_else(|| "—".into(), f)
}

pub fn temp(c: f32, fahrenheit: bool) -> String {
    if fahrenheit { format!("{:.1} °F", c * 1.8 + 32.0) } else { format!("{c:.1} °C") }
}

pub fn mhz(v: f32) -> String {
    if v >= 1000.0 { format!("{:.2} GHz", v / 1000.0) } else { format!("{v:.0} MHz") }
}

pub fn watts(v: f32) -> String {
    if v >= 100.0 { format!("{v:.0} W") } else { format!("{v:.1} W") }
}

/// 93784 -> "1:02:03:04"
pub fn uptime(s: f64) -> String {
    let s = s.max(0.0) as u64;
    let (d, h, m, s) = (s / 86400, s / 3600 % 24, s / 60 % 60, s % 60);
    if d > 0 { format!("{d}:{h:02}:{m:02}:{s:02}") } else { format!("{h}:{m:02}:{s:02}") }
}

/// Time code for the recorder: 00:00:00.00
pub fn timecode(s: f64) -> String {
    let c = (s.max(0.0) * 100.0) as u64;
    format!("{:02}:{:02}:{:02}.{:02}", c / 360000, c / 6000 % 60, c / 100 % 60, c % 100)
}

pub fn thousands(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// Unix seconds to local "2026-12-23 14:05:09".
pub fn datetime(t: f64) -> String {
    #[cfg(unix)]
    unsafe {
        let tt = t as libc::time_t;
        let mut tm: libc::tm = std::mem::zeroed();
        if !libc::localtime_r(&tt, &mut tm).is_null() {
            return format!(
                "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
                tm.tm_year + 1900,
                tm.tm_mon + 1,
                tm.tm_mday,
                tm.tm_hour,
                tm.tm_min,
                tm.tm_sec
            );
        }
    }
    // Civil-from-days, in UTC.
    let secs = t as i64;
    let z = secs.div_euclid(86400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    let y = yoe + era * 400 + i64::from(m <= 2);
    let r = secs.rem_euclid(86400);
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02} UTC", r / 3600, r / 60 % 60, r % 60)
}

pub fn now() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn units() {
        assert_eq!(bytes(0), "0 B");
        assert_eq!(bytes(1536), "2 KB");
        assert_eq!(bytes(3 << 30), "3.00 GB");
        assert_eq!(rate(125_000.0, true), "1.0 Mbit/s");
        assert_eq!(temp(100.0, true), "212.0 °F");
        assert_eq!(uptime(93784.0), "1:02:03:04");
        assert_eq!(timecode(3661.5), "01:01:01.50");
        assert_eq!(thousands(1234567), "1,234,567");
    }
}
