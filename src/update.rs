//! Looks for a newer release on GitHub. Sends nothing about this computer.

const REPO: &str = "TheLinuxITGuy/tlig-benchmark";

pub fn page() -> String {
    format!("https://github.com/{REPO}/releases")
}

/// Ok(None) when this is the newest version.
pub fn check() -> Result<Option<String>, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(std::time::Duration::from_secs(10))).build().into();
    let r = agent.get(format!("https://api.github.com/repos/{REPO}/releases/latest")).header("User-Agent", "tlig-benchmark").header("Accept", "application/vnd.github+json").call();
    let body = match r {
        Ok(mut r) => r.body_mut().read_to_string().map_err(|e| e.to_string())?,
        Err(ureq::Error::StatusCode(404)) => return Err("No release has been published yet.".into()),
        Err(e) => return Err(format!("Couldn't reach GitHub: {e}")),
    };
    let v: serde_json::Value = serde_json::from_str(&body).map_err(|_| "GitHub sent an answer this version doesn't understand.".to_owned())?;
    let tag = v["tag_name"].as_str().unwrap_or("").trim_start_matches('v').to_owned();
    Ok(newer(&tag, env!("CARGO_PKG_VERSION")).then_some(tag))
}

fn newer(a: &str, b: &str) -> bool {
    let p = |s: &str| -> Vec<u32> { s.split('.').map(|x| x.parse().unwrap_or(0)).collect() };
    p(a) > p(b)
}

#[cfg(test)]
mod tests {
    #[test]
    fn versions() {
        assert!(super::newer("0.10.0", "0.9.9") && super::newer("1.0", "0.9"));
        assert!(!super::newer("0.1.0", "0.1.0") && !super::newer("", "0.1.0"));
    }
}
