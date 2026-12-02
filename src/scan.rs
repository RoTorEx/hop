use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{self, IsTerminal, Write};
use std::path::{Path, PathBuf};
#[cfg(windows)]
use std::process::{Command as ProcessCommand, Stdio};
use std::time::{Duration, Instant};

use crate::config::{Config, identity};
use crate::registry::Registry;

const SKIP_DIRS: &[&str] = &[
    "construction_side",
    "node_modules",
    "target",
    "dist",
    "build",
    "out",
    "vendor",
    "venv",
    ".venv",
    "__pycache__",
    ".tox",
    ".cache",
    ".cargo",
    ".rustup",
    ".npm",
    ".pnpm-store",
    ".gradle",
    ".m2",
    "Library",
    "Applications",
];

pub fn run(
    user: Option<&Path>,
    config: Option<&Config>,
    root: Option<&Path>,
) -> Result<(), String> {
    let roots = match root.or_else(|| config.and_then(|c| c.scan_root.as_deref())) {
        Some(dir) => vec![std::path::absolute(dir).map_err(|e| e.to_string())?],
        None if config.map_or(cfg!(windows), |c| c.scan_all_drives) => drive_roots()?,
        None => vec![
            user.ok_or("Set a user home or supply scan --root")?
                .to_owned(),
        ],
    };
    let excluded: BTreeSet<_> = config
        .into_iter()
        .flat_map(|c| &c.excluded)
        .map(|p| identity(p))
        .collect();
    let mut found = BTreeSet::new();
    for dir in &roots {
        eprintln!("Scanning {}", dir.display());
        let mut last = Instant::now();
        let mut visited = 0;
        let projects = discover(dir, &excluded, |count, repos| {
            visited = count;
            if io::stderr().is_terminal() && last.elapsed() >= Duration::from_millis(100) {
                eprint!("\r{count} directories, {repos} repositories");
                let _ = io::stderr().flush();
                last = Instant::now();
            }
        })
        .map_err(|e| format!("{}: {e}", dir.display()))?;
        eprintln!(
            "{}{} directories, {} repositories",
            if io::stderr().is_terminal() { "\r" } else { "" },
            visited,
            projects.len()
        );
        found.extend(projects);
    }
    let registry = config.map(Registry::new);
    let mut owners = BTreeMap::new();
    let scan_roots: Vec<_> = roots.iter().map(|p| identity(p)).collect();
    let mut missing = 0;
    for entry in registry.iter().flat_map(|r| &r.entries) {
        let key = identity(&entry.path);
        if !entry.available
            && scan_roots.iter().any(|r| key.starts_with(r))
            && !excluded.iter().any(|p| key.starts_with(p))
        {
            eprintln!("Unavailable: {}", entry.path.display());
            missing += 1;
        }
        owners.insert(key, &entry.path);
    }
    let mut candidates = 0;
    for project in &found {
        let key = identity(project);
        if owners.contains_key(&key) {
            continue;
        }
        if let Some(owner) = key.ancestors().skip(1).find_map(|p| owners.get(p)) {
            eprintln!("Inside {}: {}", owner.display(), project.display());
        } else {
            eprintln!("Candidate: {}", project.display());
            candidates += 1;
        }
    }
    eprintln!(
        "Found {} repositories, {candidates} candidates, {missing} unavailable destinations.",
        found.len()
    );
    Ok(())
}

fn discover(
    root: &Path,
    excluded: &BTreeSet<PathBuf>,
    mut progress: impl FnMut(usize, usize),
) -> io::Result<Vec<PathBuf>> {
    let metadata = fs::symlink_metadata(root)?;
    if is_link(&metadata) {
        return Ok(Vec::new());
    }
    if !metadata.is_dir() {
        return Err(io::Error::other("scan root must be a directory"));
    }
    let root_key = identity(root);
    let mut dirs = vec![root.to_owned()];
    let mut found = Vec::new();
    let mut visited = 0;
    while let Some(dir) = dirs.pop() {
        let key = root_key.join(dir.strip_prefix(root).expect("descendant of scan root"));
        if excluded.iter().any(|p| key.starts_with(p)) {
            continue;
        }
        visited += 1;
        if dir.join(".git").exists() {
            found.push(dir.clone());
        }
        progress(visited, found.len());
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(e) if dir == root => return Err(e),
            Err(_) => continue,
        };
        for entry in entries.flatten() {
            if should_skip_dir(&entry.file_name().to_string_lossy()) {
                continue;
            }
            if !entry
                .file_type()
                .is_ok_and(|t| t.is_dir() && !t.is_symlink())
            {
                continue;
            }
            #[cfg(windows)]
            if !entry.metadata().is_ok_and(|m| !is_link(&m)) {
                continue;
            }
            dirs.push(entry.path());
        }
    }
    Ok(found)
}

fn is_link(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // A junction is a directory reparse point even when is_symlink is false.
        meta.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        meta.file_type().is_symlink()
    }
}

#[cfg(not(windows))]
fn drive_roots() -> Result<Vec<PathBuf>, String> {
    Err("scan_all_drives requires Windows. Use scan --root <directory>.".into())
}
#[cfg(windows)]
fn drive_roots() -> Result<Vec<PathBuf>, String> {
    // DriveInfo distinguishes fixed disks from removable and mapped network drives.
    let output = ProcessCommand::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command",
            "$ErrorActionPreference = 'Stop'; [System.IO.DriveInfo]::GetDrives() | Where-Object { $_.DriveType -eq 'Fixed' -and $_.IsReady } | ForEach-Object { $_.Name }"])
        .stdin(Stdio::null())
        .output()
        .map_err(|error| format!("Cannot find local disks using PowerShell: {error}"))?;
    if !output.status.success() {
        return Err("Cannot find local disks using PowerShell.".to_owned());
    }
    parse_local_drive_roots(&String::from_utf8_lossy(&output.stdout))
}

#[cfg(any(windows, test))]
fn parse_local_drive_roots(output: &str) -> Result<Vec<PathBuf>, String> {
    let mut roots = Vec::new();
    for line in output
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
    {
        let bytes = line.as_bytes();
        if bytes.len() != 3 || !bytes[0].is_ascii_alphabetic() || &bytes[1..] != b":\\" {
            return Err("PowerShell returned an invalid local disk path.".to_owned());
        }
        roots.push(PathBuf::from(line.to_ascii_uppercase()));
    }
    roots.sort();
    roots.dedup();
    if roots.is_empty() {
        return Err("No ready local disks found.".to_owned());
    }
    Ok(roots)
}
fn should_skip_dir(name: &str) -> bool {
    name.starts_with('.')
        || SKIP_DIRS.iter().any(|skip| {
            if cfg!(windows) {
                name.eq_ignore_ascii_case(skip)
            } else {
                name == *skip
            }
        })
        || (cfg!(windows) && is_windows_system_dir(name))
}

fn is_windows_system_dir(name: &str) -> bool {
    [
        "Windows",
        "Program Files",
        "Program Files (x86)",
        "ProgramData",
        "AppData",
        "$Recycle.Bin",
        "System Volume Information",
        "Recovery",
        "PerfLogs",
        "$Windows.~BT",
        "$Windows.~WS",
    ]
    .iter()
    .any(|skip| name.eq_ignore_ascii_case(skip))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn drive_listing_handles_multiple_disks_and_rejects_non_drive_output() {
        assert_eq!(
            parse_local_drive_roots("D:\\\r\nC:\\\r\nd:\\\r\n").unwrap(),
            vec![PathBuf::from(r"C:\"), PathBuf::from(r"D:\")]
        );
        for output in ["", "\r\n", "warning", r"\\server\share", r"C:\Projects"] {
            assert!(parse_local_drive_roots(output).is_err());
        }
    }

    #[cfg(windows)]
    #[test]
    fn windows_enumerates_ready_fixed_roots() {
        let roots = drive_roots().unwrap();
        assert!(!roots.is_empty());
        assert!(roots.iter().all(|p| p.is_absolute() && p.is_dir()));
    }

    #[test]
    fn exclusions_prune_subtrees_and_nested_repositories_are_visible() {
        let tmp = tempfile::tempdir().unwrap();
        for path in [
            "repo/.git",
            "repo/child/.git",
            "excluded/child/.git",
            "target/noise/.git",
        ] {
            fs::create_dir_all(tmp.path().join(path)).unwrap();
        }
        let excluded = BTreeSet::from([identity(&tmp.path().join("excluded"))]);
        let result = discover(tmp.path(), &excluded, |_, _| {}).unwrap();
        assert_eq!(
            result,
            [tmp.path().join("repo"), tmp.path().join("repo/child")]
        );
    }
}
