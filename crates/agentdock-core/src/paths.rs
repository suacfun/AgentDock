use std::path::{Path, PathBuf};

use directories::BaseDirs;

use crate::error::{AgentDockError, Result};

/// Resolved, AgentDock-owned directories. Agent configuration directories are
/// deliberately not part of this struct; adapters own those paths.
#[derive(Debug, Clone)]
pub struct AppPaths {
    pub home: PathBuf,
    pub db_path: PathBuf,
    pub library_dir: PathBuf,
    pub backups_dir: PathBuf,
    pub logs_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub staging_dir: PathBuf,
}

impl AppPaths {
    /// Resolve the application home from `AGENTDOCK_HOME` or the OS data dir.
    pub fn resolve() -> Result<Self> {
        if let Some(custom) = std::env::var_os("AGENTDOCK_HOME")
            && !custom.is_empty()
        {
            return Self::from_home(PathBuf::from(custom));
        }

        let base = BaseDirs::new()
            .ok_or_else(|| AgentDockError::NotFound("could not resolve the user data directory".into()))?;
        let app_dir = if cfg!(any(target_os = "windows", target_os = "macos")) {
            base.data_dir().join("AgentDock")
        } else {
            base.data_dir().join("agentdock")
        };
        Self::from_home(app_dir)
    }

    /// Build paths rooted at an explicit application home (used by tests and
    /// `AGENTDOCK_HOME`).
    pub fn from_home(home: PathBuf) -> Result<Self> {
        if home.as_os_str().is_empty() {
            return Err(AgentDockError::InvalidInput(
                "the AgentDock home directory is empty".into(),
            ));
        }
        let home = absolute_path(&home)?;
        let cache_dir = home.join("cache");
        Ok(Self {
            db_path: home.join("agentdock.db"),
            library_dir: home.join("library").join("skills"),
            backups_dir: home.join("backups"),
            logs_dir: home.join("logs"),
            staging_dir: cache_dir.join("staging"),
            cache_dir,
            home,
        })
    }

    /// Create all AgentDock-owned directories. Never touches agent directories.
    pub fn ensure(&self) -> Result<()> {
        for dir in [
            &self.home,
            &self.library_dir,
            &self.backups_dir,
            &self.logs_dir,
            &self.cache_dir,
            &self.staging_dir,
        ] {
            std::fs::create_dir_all(dir).map_err(|e| AgentDockError::io_path("create directory", dir, e))?;
        }
        restrict_permissions(&self.home);
        Ok(())
    }

    pub fn library_skill_dir(&self, content_hash: &str) -> PathBuf {
        self.library_dir.join(content_hash)
    }
}

fn absolute_path(path: &Path) -> Result<PathBuf> {
    if path.is_absolute() {
        return Ok(path.to_path_buf());
    }
    let cwd = std::env::current_dir().map_err(|e| AgentDockError::io("read current working directory", e))?;
    Ok(cwd.join(path))
}

#[cfg(unix)]
fn restrict_permissions(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    if let Ok(metadata) = std::fs::metadata(path) {
        let mut permissions = metadata.permissions();
        permissions.set_mode(0o700);
        let _ = std::fs::set_permissions(path, permissions);
    }
}

#[cfg(not(unix))]
fn restrict_permissions(_path: &Path) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_home_creates_expected_layout() {
        let tmp = tempfile::tempdir().expect("temp dir");
        let paths = AppPaths::from_home(tmp.path().join("app")).expect("paths");
        paths.ensure().expect("ensure");
        assert!(paths.db_path.ends_with("app/agentdock.db"));
        assert!(paths.library_dir.ends_with("library/skills"));
        assert!(paths.staging_dir.ends_with("cache/staging"));
        assert!(paths.backups_dir.is_dir());
    }

    #[test]
    fn empty_home_is_rejected() {
        let result = AppPaths::from_home(PathBuf::new());
        assert!(matches!(result, Err(AgentDockError::InvalidInput(_))));
    }
}
