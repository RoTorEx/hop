use std::env;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use crate::registry::Scope;

pub struct Home {
    pub user: Option<PathBuf>,
    pub directory: PathBuf,
}

impl Home {
    pub fn current(invocation_dir: Option<&Path>) -> Result<Self, String> {
        let variable = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
        let user = env::var_os(variable)
            .filter(|s| !s.is_empty())
            .map(PathBuf::from);
        let directory = if let Some(path) = env::var_os("HOP_HOME").filter(|s| !s.is_empty()) {
            let path = invocation_dir.unwrap_or(Path::new("")).join(path);
            std::path::absolute(path).map_err(|e| format!("Invalid HOP_HOME: {e}"))?
        } else {
            let binary = env::current_exe().map_err(|e| e.to_string())?;
            Self::installed(user.as_deref(), &binary)
                .or_else(|| user.as_ref().map(|p| p.join(".hop")))
                .ok_or_else(|| {
                    format!("{variable} is not set. Set HOP_HOME or use a marked installation.")
                })?
        };
        Ok(Self { user, directory })
    }

    pub fn binary(&self) -> PathBuf {
        self.directory
            .join("bin")
            .join(format!("hop{}", env::consts::EXE_SUFFIX))
    }

    pub fn installed(user: Option<&Path>, binary: &Path) -> Option<PathBuf> {
        let executable = format!("hop{}", env::consts::EXE_SUFFIX);
        if !binary
            .file_name()?
            .to_str()?
            .eq_ignore_ascii_case(&executable)
        {
            return None;
        }
        let bin = binary.parent()?;
        if bin.file_name()? != "bin" {
            return None;
        }
        let directory = bin.parent()?;
        if let Some(conventional) = user.map(|p| p.join(".hop")) {
            if conventional == directory
                || fs::canonicalize(&conventional).is_ok_and(|p| p == directory)
            {
                return Some(conventional);
            }
        }
        directory
            .join(".hop-install")
            .is_file()
            .then(|| directory.to_owned())
    }

    pub fn default_scope(&self) -> Result<Scope, String> {
        let path = self.directory.join("default-scope");
        match fs::read_to_string(&path) {
            Ok(s) => Scope::from_name(s.trim()).ok_or_else(|| {
                format!(
                    "Invalid scope in {}. Use --set-default-scope.",
                    path.display()
                )
            }),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Scope::default()),
            Err(e) => Err(format!("{}: {e}", path.display())),
        }
    }

    pub fn set_default_scope(&self, scope: Scope) -> io::Result<()> {
        fs::create_dir_all(&self.directory)?;
        write_state(
            &self.directory.join("default-scope"),
            format!("{}\n", scope.name()).as_bytes(),
            StateAccess::ReadWrite,
        )
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum StateAccess {
    ReadOnly,
    ReadWrite,
}

/// Persist private generated state using a fresh file on the same filesystem.
pub(crate) fn write_state(path: &Path, bytes: &[u8], access: StateAccess) -> io::Result<()> {
    if fs::symlink_metadata(path).is_ok_and(|m| !m.is_file()) {
        return Err(io::Error::other(format!(
            "{} must be a regular file",
            path.display()
        )));
    }
    let mut temporary = tempfile::NamedTempFile::new_in(
        path.parent()
            .ok_or_else(|| io::Error::other("missing parent"))?,
    )?;
    #[cfg(windows)]
    restrict_to_owner(temporary.path(), access)?;
    #[cfg(unix)]
    if access == StateAccess::ReadOnly {
        use std::os::unix::fs::PermissionsExt;
        temporary
            .as_file()
            .set_permissions(fs::Permissions::from_mode(0o400))?;
    }
    temporary.write_all(bytes)?;
    temporary.as_file().sync_all()?;
    temporary.persist(path)?;
    Ok(())
}

#[cfg(windows)]
fn restrict_to_owner(path: &Path, access: StateAccess) -> io::Result<()> {
    // Set the DACL on the empty staging file before any private state is written.
    // The final same-volume rename preserves it even in a shared install directory.
    let script = r#"$ErrorActionPreference = 'Stop'
$acl = [System.Security.AccessControl.FileSecurity]::new()
$acl.SetAccessRuleProtection($true, $false)
$sid = [System.Security.Principal.WindowsIdentity]::GetCurrent().User
$rule = [System.Security.AccessControl.FileSystemAccessRule]::new($sid, $env:HOP_STAGING_RIGHTS, 'Allow')
$acl.SetOwner($sid)
$acl.AddAccessRule($rule)
[System.IO.File]::SetAccessControl($env:HOP_STAGING_FILE, $acl)"#;
    let result = std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .env("HOP_STAGING_FILE", path)
        .env(
            "HOP_STAGING_RIGHTS",
            match access {
                StateAccess::ReadWrite => "FullControl",
                // Persist clears the temporary attribute and replaces the entry.
                // Neither operation needs permission to write file contents.
                StateAccess::ReadOnly => "Read, WriteAttributes, Delete",
            },
        )
        .output()?;
    if result.status.success() {
        Ok(())
    } else {
        Err(io::Error::other(
            "Cannot restrict the state file to its owner",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_conventional_or_marked_bin_owns_state() {
        let tmp = tempfile::tempdir().unwrap();
        let user = tmp.path();
        let directory = user.join(".hop");
        let executable = Path::new("bin").join(format!("hop{}", env::consts::EXE_SUFFIX));
        assert_eq!(
            Home::installed(Some(user), &directory.join(&executable)),
            Some(directory)
        );
        let custom = user.join("custom");
        fs::create_dir(&custom).unwrap();
        assert_eq!(Home::installed(Some(user), &custom.join(&executable)), None);
        fs::write(custom.join(".hop-install"), "").unwrap();
        assert_eq!(
            Home::installed(Some(user), &custom.join(&executable)),
            Some(custom.clone())
        );
        assert_eq!(
            Home::installed(Some(user), &custom.join("target/debug/hop")),
            None
        );
    }
}
