use crate::home::Home;
#[cfg(unix)]
use std::path::Path;

const HOMEBREW_MESSAGE: &str = "Installed by Homebrew. Run brew upgrade hop.";

pub fn run(home: &Home) -> Result<(), String> {
    let binary = std::env::current_exe().map_err(|e| format!("Cannot locate Hop: {e}"))?;
    if homebrew_managed(&std::fs::canonicalize(&binary).unwrap_or(binary)) {
        return Err(HOMEBREW_MESSAGE.into());
    }
    #[cfg(unix)]
    {
        unix::update(&home.directory, &home.binary())
    }
    #[cfg(not(unix))]
    {
        let _ = home;
        Err("On Windows, install the latest hop-windows-x86_64.zip after closing hop.exe.".into())
    }
}

/// Homebrew keeps every installed version under a `Cellar` directory.
pub(crate) fn homebrew_managed(binary: &std::path::Path) -> bool {
    binary
        .ancestors()
        .any(|dir| dir.file_name().is_some_and(|name| name == "Cellar"))
}

#[cfg(any(unix, test))]
fn asset(os: &str, arch: &str) -> Option<&'static str> {
    match (os, arch) {
        ("linux", "x86_64") => Some("hop-linux-x86_64.tar.gz"),
        ("linux", "aarch64") => Some("hop-linux-aarch64.tar.gz"),
        ("linux", "arm") => Some("hop-linux-armv7.tar.gz"),
        ("macos", "x86_64") => Some("hop-macos-x86_64.tar.gz"),
        ("macos", "aarch64") => Some("hop-macos-aarch64.tar.gz"),
        _ => None,
    }
}

#[cfg(unix)]
pub(crate) mod unix {
    use super::*;
    use sha2::{Digest, Sha256};
    use std::fs::{self, File, OpenOptions};
    use std::io::{self, Write};
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    use std::process::{Command, Stdio};
    use tempfile::NamedTempFile;

    #[derive(serde::Deserialize)]
    struct InstallMarker {
        repository: Option<String>,
    }

    fn repository(home: &Path) -> Result<String, String> {
        let marker = home.join(".hop-install");
        let text = match fs::read_to_string(&marker) {
            Ok(text) => text,
            Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
            Err(e) => return Err(format!("{}: {e}", marker.display())),
        };
        let marker: InstallMarker =
            toml::from_str(&text).map_err(|e| format!("{}: {e}", marker.display()))?;
        let default = env!("CARGO_PKG_REPOSITORY")
            .strip_prefix("https://github.com/")
            .ok_or("Expected a GitHub package repository")?;
        let repo = marker.repository.unwrap_or_else(|| default.to_owned());
        let valid = |part: &str| {
            !part.is_empty()
                && part != "."
                && part != ".."
                && part
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
        };
        if !repo
            .split_once('/')
            .is_some_and(|(owner, name)| valid(owner) && valid(name))
        {
            return Err("Invalid GitHub owner/repository in .hop-install".into());
        }
        Ok(repo)
    }

    pub(super) fn update(home: &Path, binary: &Path) -> Result<(), String> {
        let name = asset(std::env::consts::OS, std::env::consts::ARCH)
            .ok_or("Unsupported release platform")?;
        if !fs::symlink_metadata(binary).is_ok_and(|m| m.is_file()) {
            return Err(format!(
                "Install Hop at {} before running update",
                binary.display()
            ));
        }
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .mode(0o600)
            .open(home.join("update.lock"))
            .map_err(|e| e.to_string())?;
        fs2::FileExt::lock_exclusive(&lock).map_err(|e| e.to_string())?;
        let token = token(&home.join("gh-token")).map_err(|e| e.to_string())?;
        let archive = NamedTempFile::new().map_err(|e| e.to_string())?;
        eprintln!("Downloading {name}");
        let tag = download(&repository(home)?, name, archive.path(), token.as_deref())?;
        install(home, binary, archive.path(), &tag)
            .map_err(|e| format!("Cannot install update: {e}"))?;
        eprintln!("Updated {}", binary.display());
        Ok(())
    }

    fn token(path: &Path) -> io::Result<Option<String>> {
        match fs::symlink_metadata(path) {
            Ok(m) if !m.is_file() || m.permissions().mode() & 0o777 != 0o600 => {
                return Err(io::Error::other(
                    "gh-token must be a regular file with mode 0600",
                ));
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e),
            _ => {}
        }
        let text = fs::read_to_string(path)?;
        let value = text.trim();
        if value.is_empty()
            || !value
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"_.-".contains(&c))
        {
            return Err(io::Error::other("Invalid gh-token contents"));
        }
        Ok(Some(value.to_owned()))
    }

    #[derive(serde::Deserialize)]
    struct Release {
        tag_name: String,
        prerelease: bool,
        assets: Vec<Asset>,
    }

    #[derive(serde::Deserialize)]
    struct Asset {
        id: u64,
        name: String,
        digest: Option<String>,
    }

    fn latest_release(repo: &str, token: Option<&str>) -> Result<Release, String> {
        let metadata = NamedTempFile::new().map_err(|e| e.to_string())?;
        let url = format!("https://api.github.com/repos/{repo}/releases/latest");
        match token {
            Some(token) => {
                authenticated(&url, "application/vnd.github+json", token, metadata.path())
            }
            None => public_download(&url, metadata.path()),
        }?;
        let release: Release = serde_json::from_reader(metadata.as_file())
            .map_err(|e| format!("Invalid GitHub release metadata: {e}"))?;
        if release.prerelease || !stable_tag(&release.tag_name) {
            return Err("GitHub did not return a stable release tag".into());
        }
        Ok(release)
    }

    /// The latest stable tag from the same source and credentials as `hop update`.
    pub(crate) fn latest_tag(home: &Path) -> Result<String, String> {
        let token = token(&home.join("gh-token")).map_err(|e| e.to_string())?;
        Ok(latest_release(&repository(home)?, token.as_deref())?.tag_name)
    }

    fn download(
        repo: &str,
        name: &str,
        dest: &Path,
        token: Option<&str>,
    ) -> Result<String, String> {
        let release = latest_release(repo, token)?;
        let asset = release
            .assets
            .iter()
            .find(|asset| asset.name == name)
            .ok_or_else(|| format!("Release has no {name}"))?;
        let expected = asset
            .digest
            .as_deref()
            .and_then(|digest| digest.strip_prefix("sha256:"))
            .filter(|digest| {
                digest.len() == 64 && digest.bytes().all(|digit| digit.is_ascii_hexdigit())
            })
            .ok_or_else(|| format!("Release has no SHA-256 digest for {name}"))?;
        match token {
            Some(token) => authenticated(
                &format!(
                    "https://api.github.com/repos/{repo}/releases/assets/{}",
                    asset.id
                ),
                "application/octet-stream",
                token,
                dest,
            ),
            None => public_download(
                &format!(
                    "https://github.com/{repo}/releases/download/{}/{name}",
                    release.tag_name
                ),
                dest,
            ),
        }?;
        let mut archive = File::open(dest).map_err(|e| e.to_string())?;
        let mut digest = Sha256::new();
        io::copy(&mut archive, &mut digest).map_err(|e| e.to_string())?;
        if !format!("{:x}", digest.finalize()).eq_ignore_ascii_case(expected) {
            return Err(format!("Release archive SHA-256 mismatch for {name}"));
        }
        Ok(release.tag_name)
    }

    fn stable_tag(tag: &str) -> bool {
        let Some(version) = tag.strip_prefix('v') else {
            return false;
        };
        let mut parts = version.split('.');
        parts.clone().count() == 3
            && parts.all(|part| {
                !part.is_empty()
                    && (part.len() == 1 || !part.starts_with('0'))
                    && part.bytes().all(|digit| digit.is_ascii_digit())
            })
    }

    fn public_download(url: &str, dest: &Path) -> Result<(), String> {
        let curl = Command::new("curl")
            .args([
                "-q",
                "-fsSL",
                "--proto",
                "=https",
                "--proto-redir",
                "=https",
                "-o",
            ])
            .arg(dest)
            .arg(url)
            .status();
        if curl.is_ok_and(|s| s.success()) {
            return Ok(());
        }
        if Command::new("wget")
            .args(["--https-only", "-qO"])
            .arg(dest)
            .arg(url)
            .status()
            .is_ok_and(|s| s.success())
        {
            return Ok(());
        }
        Err("Could not download the release using curl or wget".into())
    }

    // Only the Authorization header goes over stdin. URLs and output paths are
    // separate arguments and the token never appears in the process list.
    fn authenticated(url: &str, accept: &str, token: &str, dest: &Path) -> Result<(), String> {
        let mut child = Command::new("curl")
            .args([
                "-q",
                "-fsSL",
                "--proto",
                "=https",
                "--proto-redir",
                "=https",
                "--config",
                "-",
                "-H",
            ])
            .arg(format!("Accept: {accept}"))
            .arg("-o")
            .arg(dest)
            .arg(url)
            .stdin(Stdio::piped())
            .spawn()
            .map_err(|e| format!("Cannot run curl: {e}"))?;
        let written = writeln!(
            child.stdin.take().expect("piped stdin"),
            "header = \"Authorization: Bearer {token}\""
        );
        let status = child.wait().map_err(|e| e.to_string())?;
        if written.is_ok() && status.success() {
            Ok(())
        } else {
            Err("Authenticated GitHub release download failed".into())
        }
    }

    fn install(home: &Path, binary: &Path, archive: &Path, tag: &str) -> io::Result<()> {
        let init = home.join("init.zsh");
        if fs::symlink_metadata(&init).is_ok_and(|m| !m.is_file()) {
            return Err(io::Error::other("init.zsh must be a regular file"));
        }
        let staged = NamedTempFile::new_in(
            binary
                .parent()
                .ok_or_else(|| io::Error::other("missing bin directory"))?,
        )?;
        let status = Command::new("tar")
            .arg("-xOzf")
            .arg(archive)
            .arg("hop")
            .stdout(staged.as_file().try_clone()?)
            .status()?;
        if !status.success() {
            return Err(io::Error::other(
                "Cannot extract hop from the release archive",
            ));
        }
        staged
            .as_file()
            .set_permissions(fs::Permissions::from_mode(0o755))?;
        staged.as_file().sync_all()?;
        let staged = staged.into_temp_path();
        let version = Command::new(&staged)
            .args(["--no-color", "--version"])
            .stdin(Stdio::null())
            .output()?;
        // Existing Hop builds send display text to stderr for the shell bridge.
        let text = if version.stdout.is_empty() {
            &version.stderr
        } else {
            &version.stdout
        };
        if !version.status.success() || String::from_utf8_lossy(text).trim() != format!("Hop {tag}")
        {
            return Err(io::Error::other(
                "Updated binary version does not match the release",
            ));
        }
        let probe = Command::new(&staged)
            .arg("--shell-init")
            .env("HOP_SHELL_BINARY", binary)
            .stdin(Stdio::null())
            .output()?;
        if !probe.status.success() || probe.stdout.is_empty() {
            return Err(io::Error::other(
                "Updated binary could not generate its shell bridge",
            ));
        }
        let mut bridge = NamedTempFile::new_in(home)?;
        bridge.write_all(crate::shell::loader(binary).as_bytes())?;
        bridge
            .as_file()
            .set_permissions(fs::Permissions::from_mode(0o644))?;
        bridge.as_file().sync_all()?;
        // The loader works with either binary. The binary rename commits the update.
        bridge.persist(init)?;
        File::open(home)?.sync_all()?;
        staged.persist(binary)?;
        File::open(binary.parent().expect("bin directory"))?.sync_all()
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        #[test]
        fn token_permissions_and_single_line_are_required() {
            let tmp = tempfile::tempdir().unwrap();
            let p = tmp.path().join("gh-token");
            fs::write(&p, "fixture-only").unwrap();
            fs::set_permissions(&p, fs::Permissions::from_mode(0o644)).unwrap();
            assert!(token(&p).is_err());
            fs::set_permissions(&p, fs::Permissions::from_mode(0o600)).unwrap();
            assert_eq!(token(&p).unwrap().as_deref(), Some("fixture-only"));
            fs::write(&p, "two\nlines").unwrap();
            assert!(token(&p).is_err());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn homebrew_cellar_binaries_are_detected() {
        for path in [
            "/opt/homebrew/Cellar/hop/0.9.1/bin/hop",
            "/usr/local/Cellar/hop/0.9.1/bin/hop",
            "/home/linuxbrew/.linuxbrew/Cellar/hop/0.9.1/bin/hop",
        ] {
            assert!(homebrew_managed(std::path::Path::new(path)), "{path}");
        }
        for path in [
            "/Users/me/.hop/bin/hop",
            "/Users/me/.toolbelt/hop/bin/hop",
            "/opt/homebrew/bin/hop",
            "/srv/Cellars/hop",
        ] {
            assert!(!homebrew_managed(std::path::Path::new(path)), "{path}");
        }
    }

    #[test]
    fn supported_archives() {
        for (os, cpu) in [
            ("linux", "x86_64"),
            ("linux", "arm"),
            ("linux", "aarch64"),
            ("macos", "x86_64"),
            ("macos", "aarch64"),
        ] {
            assert!(asset(os, cpu).is_some());
        }
        assert!(asset("windows", "x86_64").is_none());
    }
}
