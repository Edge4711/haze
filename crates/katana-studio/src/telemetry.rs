//! Opt-in usage ping. Off until the user says yes, and absent from a build with no
//! `HAZE_TELEMETRY_URL`. At most one request a day (one more if another amp model shows up), on its
//! own short-lived thread; no timer, nothing retried, errors ignored.
//!
//! Sent: random install id, Haze version, OS, CPU architecture, the amp's identity family.

use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// `<library>/telemetry.conf`: the answer and, after a yes, the install id (`on <id>` or `off`).
const CONF: &str = "telemetry.conf";
/// `<library>/telemetry.last`: `<day> <family>` of the last ping that arrived.
const LAST: &str = "telemetry.last";

pub fn url() -> Option<String> {
    std::env::var("HAZE_TELEMETRY_URL")
        .ok()
        .or_else(|| option_env!("HAZE_TELEMETRY_URL").map(String::from))
        .filter(|u| !u.is_empty())
}

/// `None`: not asked yet.
pub fn answer(root: &Path) -> Option<bool> {
    let c = std::fs::read_to_string(root.join(CONF)).ok()?;
    Some(c.starts_with("on "))
}

fn id(root: &Path) -> Option<String> {
    let c = std::fs::read_to_string(root.join(CONF)).ok()?;
    c.strip_prefix("on ").map(|i| i.trim().to_string())
}

/// A yes makes a fresh id; a no forgets it.
pub fn set(root: &Path, on: bool) {
    let mut b = [0u8; 16];
    let txt = if on && getrandom::getrandom(&mut b).is_ok() {
        format!(
            "on {}\n",
            b.iter().map(|x| format!("{x:02x}")).collect::<String>()
        )
    } else {
        "off\n".into()
    };
    let _ = std::fs::write(root.join(CONF), txt);
    let _ = std::fs::remove_file(root.join(LAST));
}

/// Is a ping due, given the content of `telemetry.last`? A start without an amp (`None`) counts
/// once a day; an amp counts again when it differs from the one already reported today.
fn due(last: &str, day: u64, amp: Option<&str>) -> bool {
    let (d, a) = last.trim().split_once(' ').unwrap_or((last.trim(), ""));
    d.parse() != Ok(day) || amp.is_some_and(|x| x != a)
}

fn body(id: &str, amp: Option<&str>) -> String {
    serde_json::json!({
        "id": id,
        "version": env!("CARGO_PKG_VERSION"),
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "amp": amp,
    })
    .to_string()
}

/// `amp`: identity family as hex, e.g. `0705`.
pub fn ping(root: &Path, amp: Option<String>) {
    let (Some(url), Some(id)) = (url(), id(root)) else {
        return;
    };
    let day = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() / 86_400);
    let last = root.join(LAST);
    if !due(
        &std::fs::read_to_string(&last).unwrap_or_default(),
        day,
        amp.as_deref(),
    ) {
        return;
    }
    std::thread::spawn(move || {
        let sent = ureq::AgentBuilder::new()
            .timeout(Duration::from_secs(10))
            .user_agent(concat!("Haze/", env!("CARGO_PKG_VERSION")))
            .build()
            .post(&url)
            .set("Content-Type", "application/json")
            .send_string(&body(&id, amp.as_deref()));
        if sent.is_ok() {
            let _ = std::fs::write(last, format!("{day} {}", amp.unwrap_or_default()));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn once_a_day_and_once_more_for_an_amp() {
        assert!(due("", 10, None));
        assert!(!due("10 ", 10, None));
        assert!(due("10 ", 10, Some("0705")));
        assert!(!due("10 0705", 10, Some("0705")));
        assert!(!due("10 0705", 10, None));
        assert!(due("10 0705", 11, None));
    }

    #[test]
    fn off_until_yes_and_a_no_forgets_the_id() {
        let d = std::env::temp_dir().join(format!("haze-tel-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        assert_eq!((answer(&d), id(&d)), (None, None));
        set(&d, true);
        assert_eq!(answer(&d), Some(true));
        assert_eq!(id(&d).unwrap().len(), 32);
        set(&d, false);
        assert_eq!((answer(&d), id(&d)), (Some(false), None));
        std::fs::remove_dir_all(d).unwrap();
    }
}
