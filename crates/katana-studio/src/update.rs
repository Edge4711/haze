//! Update check: asks GitHub for the latest release at most once a day, when the window starts,
//! on its own short-lived thread. No timer, nothing downloaded or installed; errors are ignored.
//! The switch in Settings turns it off.

use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Where the button goes. Fixed: nothing from the reply is ever opened.
pub const PAGE: &str = "https://github.com/wiktor-jozwiak/haze/releases/latest";
const API: &str = "https://api.github.com/repos/wiktor-jozwiak/haze/releases/latest";
/// Present: the check is off.
const OFF: &str = "update.off";
/// `<day> <version>` of the last reply.
const LAST: &str = "update.last";

pub fn enabled(root: &Path) -> bool {
    !root.join(OFF).exists()
}

pub fn set(root: &Path, on: bool) {
    let _ = if on {
        std::fs::remove_file(root.join(OFF))
    } else {
        std::fs::write(root.join(OFF), "")
    };
}

/// `v1.2.3` or `1.2.3`; anything else (a pre-release included) is `None`.
fn parse(v: &str) -> Option<[u32; 3]> {
    let mut it = v
        .strip_prefix('v')
        .unwrap_or(v)
        .split('.')
        .map(|x| x.parse().ok());
    let r = [it.next()??, it.next()??, it.next()??];
    it.next().is_none().then_some(r)
}

/// `latest` as `1.2.3`, if it is newer than this build.
fn newer(latest: &str) -> Option<String> {
    let l = parse(latest)?;
    (l > parse(env!("CARGO_PKG_VERSION"))?).then(|| format!("{}.{}.{}", l[0], l[1], l[2]))
}

/// Calls `found` with a newer version: at once if today's answer is cached, else from the thread.
pub fn check(root: &Path, found: impl FnOnce(String) + Send + 'static) {
    if !enabled(root) {
        return;
    }
    let day = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() / 86_400);
    let last = root.join(LAST);
    let cached = std::fs::read_to_string(&last).unwrap_or_default();
    if let Some((d, v)) = cached.trim().split_once(' ') {
        if d.parse() == Ok(day) {
            if let Some(v) = newer(v) {
                found(v);
            }
            return;
        }
    }
    let url = std::env::var("HAZE_UPDATE_URL").unwrap_or_else(|_| API.into());
    std::thread::spawn(move || {
        let reply = ureq::AgentBuilder::new()
            .timeout(Duration::from_secs(10))
            .user_agent(concat!("Haze/", env!("CARGO_PKG_VERSION")))
            .build()
            .get(&url)
            .call()
            .ok()
            .and_then(|r| r.into_string().ok());
        let tag = reply
            .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
            .and_then(|j| j["tag_name"].as_str().map(String::from));
        let Some(tag) = tag.filter(|t| parse(t).is_some()) else {
            return;
        };
        let _ = std::fs::write(last, format!("{day} {tag}"));
        if let Some(v) = newer(&tag) {
            found(v);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_higher_release_counts() {
        assert_eq!(newer("v99.0.0").as_deref(), Some("99.0.0"));
        assert_eq!(newer(env!("CARGO_PKG_VERSION")), None);
        assert_eq!(newer("v0.3.0"), None);
        assert_eq!(newer("v99.0.0-rc1"), None);
        assert_eq!(newer("nightly"), None);
        assert!(parse("0.10.0") > parse("0.9.9"));
    }
}
