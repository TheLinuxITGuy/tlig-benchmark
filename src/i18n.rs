//! Interface languages. The English text is the key, so anything not yet
//! translated simply shows in English.

use std::cell::Cell;

thread_local! {
    /// Only the interface thread translates.
    static LANG: Cell<usize> = const { Cell::new(0) };
}

pub const LANGUAGES: [(&str, &str); 5] = [("en", "English"), ("es", "Español"), ("fr", "Français"), ("de", "Deutsch"), ("pt", "Português (Brasil)")];

/// "" follows the system.
pub fn set(code: &str) {
    let sys;
    let code = if code.is_empty() {
        sys = ["LC_ALL", "LC_MESSAGES", "LANG"].iter().find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty())).unwrap_or_default();
        sys.get(..2).unwrap_or("en")
    } else {
        code
    };
    LANG.set(LANGUAGES.iter().position(|l| l.0 == code).unwrap_or(0));
}

pub fn t(key: &str) -> &str {
    let l = LANG.get();
    if l == 0 {
        return key;
    }
    table().get(key).map_or(key, |r| r[l - 1])
}

fn table() -> &'static std::collections::HashMap<&'static str, [&'static str; 4]> {
    static T: std::sync::OnceLock<std::collections::HashMap<&'static str, [&'static str; 4]>> = std::sync::OnceLock::new();
    T.get_or_init(|| {
        include_str!("../assets/languages.tsv")
            .lines()
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .filter_map(|l| {
                let f: Vec<&str> = l.split('\t').collect();
                Some((*f.first()?, f.get(1..5)?.try_into().ok()?))
            })
            .collect()
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_line_has_every_language() {
        let mut seen = std::collections::HashSet::new();
        for l in include_str!("../assets/languages.tsv").lines().filter(|l| !l.is_empty() && !l.starts_with('#')) {
            let f: Vec<&str> = l.split('\t').collect();
            assert!(f.len() == 5 && f.iter().all(|x| !x.trim().is_empty()), "{l}");
            assert!(seen.insert(f[0]), "twice: {}", f[0]);
        }
        assert!(seen.len() > 100);
    }
}
