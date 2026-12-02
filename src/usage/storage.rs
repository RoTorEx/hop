use fs2::FileExt;
use serde_json::Value;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use super::RECORD_BYTES;

pub(super) fn regular(path: &Path) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(meta) if !meta.file_type().is_file() => {
            Err(io::Error::other("log destination is not a regular file"))
        }
        Ok(_) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}
fn private_open(path: &Path, truncate: bool) -> io::Result<File> {
    regular(path)?;
    let mut options = OpenOptions::new();
    options.create(true).write(true).read(true);
    if truncate {
        options.truncate(true);
    } else {
        options.append(true);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options.open(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(fs::Permissions::from_mode(0o600))?;
    }
    Ok(file)
}
pub(super) fn segment(path: &Path, index: usize) -> PathBuf {
    if index == 0 {
        path.to_owned()
    } else {
        path.with_file_name(format!(
            "{}.{}",
            path.file_name().unwrap().to_string_lossy(),
            index
        ))
    }
}
fn remove(path: &Path) -> io::Result<()> {
    regular(path)?;
    match fs::remove_file(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}
fn lock_exclusive(lock: &File) -> io::Result<()> {
    let deadline = Instant::now() + Duration::from_secs(1);
    loop {
        match lock.try_lock_exclusive() {
            Ok(()) => return Ok(()),
            Err(e)
                if e.raw_os_error() == fs2::lock_contended_error().raw_os_error()
                    && Instant::now() < deadline =>
            {
                std::thread::sleep(Duration::from_millis(2))
            }
            Err(e) => return Err(e),
        }
    }
}

pub(super) fn append(
    path: &Path,
    line: &[u8],
    now: u64,
    limit: u64,
    count: usize,
    retention: u64,
) -> io::Result<()> {
    if line.len() > RECORD_BYTES || line.len() as u64 > limit {
        return Err(io::Error::other("usage event too large"));
    }
    let directory = path
        .parent()
        .ok_or_else(|| io::Error::other("missing log directory"))?;
    fs::create_dir_all(directory)?;
    if fs::symlink_metadata(directory)?.file_type().is_symlink() {
        return Err(io::Error::other("symlink log directory"));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(directory, fs::Permissions::from_mode(0o700))?;
    }
    // A separate inode survives renames; the OS releases its lock after a crash.
    let lock = private_open(&path.with_extension("lock"), false)?;
    lock_exclusive(&lock)?;
    for index in 0..count {
        regular(&segment(path, index))?;
    }
    // Prune by record time once daily, not file mtime (an active file may span months).
    let marker = path.with_extension("retention");
    regular(&marker)?;
    let last = fs::read_to_string(&marker)
        .ok()
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);
    if last / 86400 != now / 86400 || last > now {
        for index in 0..count {
            let current = segment(path, index);
            if !current.exists() {
                continue;
            }
            let contents = fs::read_to_string(&current)?;
            let kept = contents
                .lines()
                .filter(|s| {
                    serde_json::from_str::<Value>(s)
                        .ok()
                        .and_then(|v| v["epoch_seconds"].as_u64())
                        .is_some_and(|t| t >= now.saturating_sub(retention))
                })
                .collect::<Vec<_>>()
                .join("\n");
            let temp = path.with_extension("retention-tmp");
            let mut file = private_open(&temp, true)?;
            if !kept.is_empty() {
                writeln!(file, "{kept}")?;
            }
            file.sync_data()?;
            fs::rename(temp, current)?;
        }
        let mut file = private_open(&marker, true)?;
        write!(file, "{now}")?;
    }
    if fs::metadata(path).map(|m| m.len()).unwrap_or(0) + line.len() as u64 > limit {
        remove(&segment(path, count - 1))?;
        for index in (0..count - 1).rev() {
            let old = segment(path, index);
            if old.exists() {
                fs::rename(old, segment(path, index + 1))?;
            }
        }
    }
    let mut file = private_open(path, false)?;
    file.write_all(line)?;
    Ok(())
}
