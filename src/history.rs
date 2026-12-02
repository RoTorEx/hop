use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};

use crate::home::{StateAccess, write_state};
use crate::registry::{DestinationNames, Entry, Registry, Scope, compare_paths};
use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Count {
    #[serde(default)]
    pub name: String,
    pub path: PathBuf,
    pub jumps: u64,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct FileHistory {
    #[serde(default = "version_one")]
    version: u32,
    #[serde(default)]
    projects: Vec<Count>,
}
fn version_one() -> u32 {
    1
}

pub type History = BTreeMap<String, Count>;

pub fn load(home: &Path, names: &DestinationNames) -> io::Result<History> {
    let path = home.join("history.toml");
    let raw = match fs::read_to_string(&path) {
        Ok(raw) => raw,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(History::new()),
        Err(e) => return Err(e),
    };
    let history: FileHistory =
        toml::from_str(&raw).map_err(|e| io::Error::other(format!("{}: {e}", path.display())))?;
    if !(1..=2).contains(&history.version) {
        return Err(io::Error::other("Unsupported history version"));
    }
    let mut result = History::new();
    for mut entry in history.projects {
        if entry.name.is_empty() && history.version == 2 {
            return Err(io::Error::other(
                "Version 2 history requires destination names",
            ));
        }
        if let Some(name) = names.get(&entry.path) {
            entry.name.clone_from(name);
        } else if entry.name.is_empty() {
            entry.name = names
                .values()
                .filter(|name| entry.path.ends_with(Path::new(name.as_str())))
                .max_by_key(|name| name.len())
                .cloned()
                .unwrap_or_else(|| leaf_name(&entry.path));
        }
        let jumps = entry.jumps;
        result
            .entry(entry.name.clone())
            .and_modify(|count| count.jumps = count.jumps.saturating_add(jumps))
            .or_insert(entry);
    }
    for (path, name) in names {
        if let Some(entry) = result.get_mut(name) {
            entry.path.clone_from(path);
        }
    }
    Ok(result)
}

fn leaf_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

pub fn record(home: &Path, names: &DestinationNames, path: &Path) -> io::Result<()> {
    fs::create_dir_all(home)?;
    let mut options = OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    // A separate inode remains locked across atomic replacements of history.toml.
    let lock = options.open(home.join("history.lock"))?;
    fs2::FileExt::lock_exclusive(&lock)?;
    let mut history = load(home, names)?;
    let name = names.get(path).cloned().unwrap_or_else(|| leaf_name(path));
    let entry = history.entry(name.clone()).or_insert_with(|| Count {
        name,
        path: path.to_owned(),
        jumps: 0,
    });
    entry.jumps = entry.jumps.saturating_add(1);
    entry.path = path.to_owned();
    let contents = toml::to_string(&FileHistory {
        version: 2,
        projects: history.into_values().collect(),
    })
    .map_err(io::Error::other)?;
    write_state(
        &home.join("history.toml"),
        contents.as_bytes(),
        StateAccess::ReadWrite,
    )
}

pub fn ranked<'a>(
    registry: &'a Registry,
    scope: Scope,
    history: &History,
) -> Vec<(&'a Entry, u64)> {
    let mut rows: Vec<_> = registry
        .in_scope(Some(scope))
        .filter(|e| e.available)
        .map(|e| (e, history.get(&e.name).map_or(0, |c| c.jumps)))
        .collect();
    rows.sort_by(|(a, ac), (b, bc)| bc.cmp(ac).then_with(|| compare_paths(&a.path, &b.path)));
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn old_numeric_counts_keep_the_full_u64_range() {
        let home = tempfile::tempdir().unwrap();
        let path = home.path().join("repo");
        let names = DestinationNames::from([(path.clone(), "repo".into())]);
        fs::write(
            home.path().join("history.toml"),
            format!(
                "version = 2\n[[projects]]\nname='repo'\npath={}\njumps={}\n",
                serde_json::json!(path),
                u64::MAX
            ),
        )
        .unwrap();
        record(home.path(), &names, &path).unwrap();
        assert_eq!(load(home.path(), &names).unwrap()["repo"].jumps, u64::MAX);
    }
    #[test]
    fn v1_paths_merge_and_follow_a_registered_move() {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(tmp.path().join("history.toml"), "version=1\n[[projects]]\npath='/old/api'\njumps=3\n[[projects]]\npath='/older/api'\njumps=5").unwrap();
        let path = tmp.path().join("new/api");
        let history = load(
            tmp.path(),
            &DestinationNames::from([(path.clone(), "api".into())]),
        )
        .unwrap();
        assert_eq!((history["api"].jumps, &history["api"].path), (8, &path));
    }
}
