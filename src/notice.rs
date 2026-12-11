//! A one-line notice about a newer release, read from a daily cached check.
//!
//! The visible command never waits for the network. When the cached result is
//! older than a day, Hop records the attempt and starts a detached copy of
//! itself with `--refresh-update-check`, which asks the same release source as
//! `hop update` and stores the answer for the next run.

use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

pub const DISABLE_VARIABLE: &str = "HOP_NO_UPDATE_CHECK";
const CACHE: &str = "update-check.toml";
const INTERVAL_SECONDS: u64 = 24 * 60 * 60;

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Cache {
    /// Unix time of the last started check.
    checked: u64,
    /// The latest stable tag the last successful check found.
    #[serde(skip_serializing_if = "Option::is_none")]
    latest: Option<String>,
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

fn load(home: &Path) -> Cache {
    fs::read_to_string(home.join(CACHE))
        .ok()
        .and_then(|text| toml::from_str(&text).ok())
        .unwrap_or_default()
}

fn save(home: &Path, cache: &Cache) {
    if let Ok(text) = toml::to_string(cache) {
        let _ = fs::create_dir_all(home);
        let _ = crate::home::write_state(&home.join(CACHE), text.as_bytes());
    }
}

/// Parse `vX.Y.Z` into comparable numbers.
fn version(tag: &str) -> Option<(u64, u64, u64)> {
    let mut parts = tag.strip_prefix('v')?.split('.');
    let mut next = || parts.next()?.parse::<u64>().ok();
    let parsed = (next()?, next()?, next()?);
    parts.next().is_none().then_some(parsed)
}

/// The cached newer tag, if the cache names a release after `current`.
fn newer(cache: &Cache, current: &str) -> Option<String> {
    let latest = cache.latest.as_deref()?;
    (version(latest)? > version(current)?).then(|| latest.to_owned())
}

/// Print the notice from the cache and start a background refresh when it is stale.
pub fn show(home: &Path, color: bool) {
    if std::env::var_os(DISABLE_VARIABLE).is_some() {
        return;
    }
    let current = concat!("v", env!("CARGO_PKG_VERSION"));
    let mut cache = load(home);
    if let Some(latest) = newer(&cache, current) {
        let binary = std::env::current_exe()
            .ok()
            .map(|path| fs::canonicalize(&path).unwrap_or(path));
        let homebrew = binary
            .as_deref()
            .is_some_and(crate::update::homebrew_managed);
        let command = if homebrew {
            "brew upgrade hop"
        } else {
            "hop update"
        };
        // Human views start with an empty line, which separates the notice.
        eprintln!(
            "{}",
            crate::ui::update_notice(&latest, current, command, color)
        );
    }
    let time = now();
    if time.saturating_sub(cache.checked) >= INTERVAL_SECONDS || cache.checked > time {
        // Claim the check first so that concurrent runs start one refresh.
        cache.checked = time;
        save(home, &cache);
        start_refresh(home);
    }
}

#[cfg(unix)]
fn start_refresh(home: &Path) {
    use std::process::{Command, Stdio};
    if let Ok(binary) = std::env::current_exe() {
        // Null streams keep the shell bridge from waiting on the child's output.
        let _ = Command::new(binary)
            .arg("--refresh-update-check")
            .env("HOP_HOME", home)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
    }
}

#[cfg(not(unix))]
fn start_refresh(_home: &Path) {}

/// Ask the release source for its latest stable tag and cache it. Failures keep the old answer.
pub fn refresh(home: &Path) {
    #[cfg(unix)]
    if let Ok(tag) = crate::update::unix::latest_tag(home) {
        save(
            home,
            &Cache {
                checked: now(),
                latest: Some(tag),
            },
        );
    }
    #[cfg(not(unix))]
    let _ = home;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cache(latest: &str) -> Cache {
        Cache {
            checked: 0,
            latest: Some(latest.into()),
        }
    }

    #[test]
    fn only_a_strictly_newer_stable_tag_is_reported() {
        assert_eq!(newer(&cache("v0.9.2"), "v0.9.1").as_deref(), Some("v0.9.2"));
        assert_eq!(
            newer(&cache("v0.10.0"), "v0.9.9").as_deref(),
            Some("v0.10.0")
        );
        assert_eq!(
            newer(&cache("v1.0.0"), "v0.99.99").as_deref(),
            Some("v1.0.0")
        );
        for latest in [
            "v0.9.1", "v0.9.0", "v0.8.10", "0.9.2", "v0.9", "v0.9.2.1", "vx.y.z",
        ] {
            assert_eq!(newer(&cache(latest), "v0.9.1"), None, "{latest}");
        }
        assert_eq!(newer(&Cache::default(), "v0.9.1"), None);
    }

    #[test]
    fn a_broken_cache_reads_as_never_checked() {
        let home = tempfile::tempdir().unwrap();
        for text in ["", "checked = 'soon'", "checked = 1\nextra = 2", "["] {
            fs::write(home.path().join(CACHE), text).unwrap();
            let cache = load(home.path());
            assert_eq!((cache.checked, cache.latest), (0, None), "{text:?}");
        }
        save(home.path(), &cache("v1.2.3"));
        assert_eq!(load(home.path()).latest.as_deref(), Some("v1.2.3"));
    }
}
