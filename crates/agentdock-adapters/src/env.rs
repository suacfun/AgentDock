use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use agentdock_core::models::CustomAgentPaths;
use directories::BaseDirs;

/// Injectable environment for adapters. Production code reads the current
/// process; tests construct a temporary home and PATH so real user configs are
/// never touched.
#[derive(Debug, Clone)]
pub struct AdapterEnvironment {
    home: PathBuf,
    vars: BTreeMap<String, OsString>,
}

impl AdapterEnvironment {
    pub fn from_process() -> Self {
        let vars = std::env::vars_os()
            .map(|(key, value)| (key.to_string_lossy().to_ascii_uppercase(), value))
            .collect();
        // Respect explicit HOME / USERPROFILE before the platform directory.
        // Tests, portable profiles, and the release smoke flow rely on this
        // separation; falling back to known-folder resolution keeps a normal
        // Explorer-launched Windows session working.
        let home = std::env::var_os("HOME")
            .filter(|value| !value.is_empty())
            .or_else(|| std::env::var_os("USERPROFILE").filter(|value| !value.is_empty()))
            .map(PathBuf::from)
            .or_else(|| BaseDirs::new().map(|dirs| dirs.home_dir().to_path_buf()))
            .unwrap_or_else(|| PathBuf::from("."));
        Self { home, vars }
    }

    pub fn with_home(home: impl Into<PathBuf>) -> Self {
        let home = home.into();
        let mut env = Self {
            home: home.clone(),
            vars: BTreeMap::new(),
        };
        env.vars.insert("HOME".into(), home.as_os_str().to_os_string());
        env.vars
            .insert("USERPROFILE".into(), home.as_os_str().to_os_string());
        env
    }

    pub fn with_var(mut self, key: &str, value: impl AsRef<OsStr>) -> Self {
        self.vars
            .insert(key.to_ascii_uppercase(), value.as_ref().to_os_string());
        self
    }

    pub fn with_path(mut self, path: &Path) -> Self {
        self.vars.insert("PATH".into(), path.as_os_str().to_os_string());
        self
    }

    pub fn home_dir(&self) -> &Path {
        &self.home
    }

    pub fn var(&self, key: &str) -> Option<&OsStr> {
        self.vars.get(&key.to_ascii_uppercase()).map(|v| v.as_os_str())
    }

    pub fn var_string(&self, key: &str) -> Option<String> {
        self.var(key).map(|v| v.to_string_lossy().into_owned())
    }

    pub fn var_path(&self, key: &str) -> Option<PathBuf> {
        let value = self.var(key)?;
        if value.is_empty() {
            None
        } else {
            Some(PathBuf::from(value))
        }
    }

    pub fn search_path(&self) -> OsString {
        self.var("PATH").unwrap_or_default().to_os_string()
    }

    pub fn path_extensions(&self) -> Vec<String> {
        self.var_string("PATHEXT")
            .unwrap_or_else(|| ".COM;.EXE;.BAT;.CMD".into())
            .split(';')
            .filter(|ext| !ext.trim().is_empty())
            .map(|ext| ext.trim().to_ascii_lowercase())
            .collect()
    }
}

/// User settings overrides. Relative path values are rejected by the service
/// before reaching adapters; adapters require absolute paths.
#[derive(Debug, Clone, Default)]
pub struct AdapterOverrides {
    pub config_path: Option<PathBuf>,
    pub skills_path: Option<PathBuf>,
    pub cli_path: Option<PathBuf>,
}

impl AdapterOverrides {
    pub fn from_settings(paths: Option<&CustomAgentPaths>) -> Self {
        let convert = |value: Option<&String>| {
            value
                .map(|p| p.trim())
                .filter(|p| !p.is_empty())
                .map(PathBuf::from)
        };
        Self {
            config_path: convert(paths.and_then(|p| p.config_path.as_ref())),
            skills_path: convert(paths.and_then(|p| p.skills_path.as_ref())),
            cli_path: convert(paths.and_then(|p| p.cli_path.as_ref())),
        }
    }

    pub fn is_custom(&self) -> bool {
        self.config_path.is_some() || self.skills_path.is_some() || self.cli_path.is_some()
    }
}
