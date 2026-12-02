//! Bounded local outcomes. Paths, raw arguments and source content never enter the event stream.
mod storage;

use fs2::FileExt;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io;
use std::path::PathBuf;
use std::sync::{
    OnceLock,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use storage::{append, regular, segment};

const SEGMENT_BYTES: u64 = 2 * 1024 * 1024;
const SEGMENTS: usize = 5;
const RETENTION_SECONDS: u64 = 90 * 86400;
const RECORD_BYTES: usize = 4096;
static LOGGER: OnceLock<Logger> = OnceLock::new();
static WARNED: AtomicBool = AtomicBool::new(false);
struct Logger {
    path: PathBuf,
    app: &'static str,
    run: String,
}

pub fn init(app: &'static str, path: PathBuf) {
    let _ = LOGGER.set(Logger {
        path,
        app,
        run: format!("{}-{}", std::process::id(), nanos()),
    });
}
fn nanos() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos()
}
fn seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
fn token(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 80
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
}

/// Only scalar counts, booleans and explicitly permitted categorical fields survive.
pub fn safe_fields(fields: Value) -> Value {
    let mut safe = serde_json::Map::new();
    if let Value::Object(fields) = fields {
        for (key, value) in fields.into_iter().take(32) {
            if !token(&key) {
                continue;
            }
            match &value {
                Value::Number(_) | Value::Bool(_) => {
                    safe.insert(key, value);
                }
                Value::String(s)
                    if matches!(
                        key.as_str(),
                        "stage"
                            | "mode"
                            | "provider"
                            | "model"
                            | "error_code"
                            | "reason"
                            | "source"
                            | "status"
                    ) && token(s) =>
                {
                    safe.insert(key, value);
                }
                _ => {}
            }
        }
    }
    Value::Object(safe)
}

pub fn event(action: &str, result: &str, fields: Value) {
    emit(action, result, fields, None);
}
fn emit(action: &str, result: &str, fields: Value, duration: Option<u128>) {
    let Some(logger) = LOGGER.get() else {
        return;
    };
    if !token(action) || !token(result) {
        return;
    }
    let now = SystemTime::now();
    let timestamp = chrono::DateTime::<chrono::Utc>::from(now)
        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    let record = json!({"schema_version":1,"timestamp":timestamp,"epoch_seconds":seconds(),"app":logger.app,"app_version":env!("CARGO_PKG_VERSION"),"run_id":logger.run,"operation_id":null,"action":action,"result":result,"duration_ms":duration,"fields":safe_fields(fields)});
    let write = serde_json::to_vec(&record)
        .map_err(io::Error::other)
        .and_then(|mut line| {
            line.push(b'\n');
            append(
                &logger.path,
                &line,
                seconds(),
                SEGMENT_BYTES,
                SEGMENTS,
                RETENTION_SECONDS,
            )
        });
    if write.is_err() && !WARNED.swap(true, Ordering::Relaxed) {
        eprintln!(
            "{}: usage logging unavailable; the operation continues",
            logger.app
        );
    }
}

pub fn record_search(mode: &str, result: &str, duration: Duration) {
    emit(
        "project_search",
        result,
        json!({"mode": mode}),
        Some(duration.as_millis()),
    );
}

type SearchSummary = BTreeMap<(&'static str, &'static str), (u64, u128)>;

pub fn search_summary() -> io::Result<SearchSummary> {
    let mut summary = BTreeMap::new();
    let Some(logger) = LOGGER.get() else {
        return Ok(summary);
    };
    let path = &logger.path;
    let lock_path = path.with_extension("lock");
    regular(&lock_path)?;
    let lock = match File::open(lock_path) {
        Ok(lock) => lock,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(summary),
        Err(error) => return Err(error),
    };
    FileExt::lock_shared(&lock)?;

    let cutoff = seconds().saturating_sub(RETENTION_SECONDS);
    for index in 0..SEGMENTS {
        let current = segment(path, index);
        regular(&current)?;
        let contents = match fs::read_to_string(current) {
            Ok(contents) => contents,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error),
        };
        for event in contents
            .lines()
            .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        {
            if event["action"] != "project_search"
                || event["epoch_seconds"]
                    .as_u64()
                    .is_none_or(|time| time < cutoff)
            {
                continue;
            }
            let mode = match event["fields"]["mode"].as_str() {
                Some("default") => "default",
                Some("frequent") => "frequent",
                _ => continue,
            };
            let result = match event["result"].as_str() {
                Some("selected") => "selected",
                Some("canceled") => "canceled",
                _ => continue,
            };
            if let Some(duration_ms) = event["duration_ms"].as_u64() {
                let (count, total_ms) = summary.entry((mode, result)).or_default();
                *count += 1;
                *total_ms += u128::from(duration_ms);
            }
        }
    }
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicU64;
    static SEQUENCE: AtomicU64 = AtomicU64::new(0);
    fn scratch() -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "usage-test-{}-{}-{}",
            std::process::id(),
            nanos(),
            SEQUENCE.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&p).unwrap();
        p
    }
    #[test]
    fn rotation_and_age_preserve_recent_records_and_bound_bytes() {
        let root = scratch();
        let p = root.join("events.jsonl");
        for n in 0..30 {
            let line = format!("{{\"epoch_seconds\":1000000,\"n\":{n}}}\n");
            append(&p, line.as_bytes(), 1000000, 120, 3, 100).unwrap();
        }
        let total: u64 = (0..3)
            .map(|i| fs::metadata(segment(&p, i)).map(|m| m.len()).unwrap_or(0))
            .sum();
        assert!(total <= 360);
        append(&p, b"{\"epoch_seconds\":2000000}\n", 2000000, 120, 3, 100).unwrap();
        for i in 0..3 {
            if let Ok(s) = fs::read_to_string(segment(&p, i)) {
                assert!(!s.contains("1000000"));
            }
        }
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn concurrent_writers_keep_complete_unique_records() {
        let root = scratch();
        let p = root.join("events.jsonl");
        let writers = (0..8)
            .map(|i| {
                let p = p.clone();
                std::thread::spawn(move || {
                    for n in 0..30 {
                        let line = format!("{{\"epoch_seconds\":1000000,\"id\":{}}}\n", i * 30 + n);
                        append(&p, line.as_bytes(), 1000000, 100000, 5, 100).unwrap();
                    }
                })
            })
            .collect::<Vec<_>>();
        for writer in writers {
            writer.join().unwrap();
        }
        let contents = fs::read_to_string(p).unwrap();
        let ids = contents
            .lines()
            .map(|s| {
                serde_json::from_str::<Value>(s).unwrap()["id"]
                    .as_u64()
                    .unwrap()
            })
            .collect::<std::collections::HashSet<_>>();
        assert_eq!(ids.len(), 240);
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn content_is_not_serialized_and_invalid_storage_fails_safely() {
        let v = safe_fields(
            json!({"count":3,"mode":"plain","title":"SENSITIVE_MARKER","error":"/private/secret","payload":{"token":"SECRET"},"stage":"secret/path"}),
        );
        assert_eq!(v, json!({"count":3,"mode":"plain"}));
        let root = scratch();
        let p = root.join("events.jsonl");
        fs::create_dir(&p).unwrap();
        assert!(append(&p, b"{}\n", 1000000, 120, 3, 100).is_err());
        fs::remove_dir_all(root).unwrap();
    }
}
