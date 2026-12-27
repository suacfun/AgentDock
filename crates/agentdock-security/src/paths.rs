use std::path::{Component, Path, PathBuf};

use agentdock_core::{AgentDockError, Result};

/// Validate a relative path and rebuild it from normal components only.
/// Rejects absolute paths, parent traversal, Windows prefixes, and NUL bytes.
pub fn safe_relative(relative: &str) -> Result<PathBuf> {
    if relative.is_empty() || relative.contains('\0') {
        return Err(AgentDockError::Security("empty or NUL relative path".into()));
    }
    let path = Path::new(relative);
    safe_relative_path(path)
}

pub fn safe_relative_path(path: &Path) -> Result<PathBuf> {
    if path.is_absolute() {
        return Err(AgentDockError::Security(format!(
            "absolute paths are not allowed: {}",
            path.display()
        )));
    }
    let mut clean = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Normal(part) => clean.push(part),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(AgentDockError::Security(format!(
                    "path traversal or root component is not allowed: {}",
                    path.display()
                )));
            }
        }
    }
    if clean.as_os_str().is_empty() {
        return Err(AgentDockError::Security(
            "relative path resolves to no file".into(),
        ));
    }
    Ok(clean)
}

/// Safely split a relative string on both `/` and `\`, then validate.
pub fn safe_relative_any(relative: &str) -> Result<PathBuf> {
    if relative.is_empty() || relative.contains('\0') {
        return Err(AgentDockError::Security("empty or NUL relative path".into()));
    }
    let normalized = relative.replace('\\', "/");
    let bytes = normalized.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return Err(AgentDockError::Security(format!(
            "absolute paths are not allowed: {relative}"
        )));
    }
    safe_relative(&normalized)
}

/// Join a relative path under a root and prove the result stays under the
/// canonical root. The returned path is not yet canonicalized (the target may
/// not exist), but its deepest existing ancestor is checked.
pub fn safe_join(root: &Path, relative: &str) -> Result<PathBuf> {
    let relative = safe_relative_any(relative)?;
    let root_canonical = root
        .canonicalize()
        .map_err(|e| AgentDockError::io_path("resolve", root, e))?;
    let candidate = root_canonical.join(&relative);
    ensure_within(&root_canonical, &candidate)?;
    Ok(candidate)
}

/// Verify that `candidate` is inside `root`, comparing canonical existing
/// ancestors so this also works for files that will be created.
pub fn ensure_within(root: &Path, candidate: &Path) -> Result<()> {
    let root_canonical = root
        .canonicalize()
        .map_err(|e| AgentDockError::io_path("resolve", root, e))?;
    let absolute_candidate = if candidate.is_absolute() {
        candidate.to_path_buf()
    } else {
        std::env::current_dir()
            .map_err(|e| AgentDockError::io("read current directory", e))?
            .join(candidate)
    };
    let mut existing = absolute_candidate.as_path();
    loop {
        if existing.exists() {
            let canonical = existing
                .canonicalize()
                .map_err(|e| AgentDockError::io_path("resolve", existing, e))?;
            if !canonical.starts_with(&root_canonical) {
                return Err(AgentDockError::Security(format!(
                    "path '{}' is outside allowed root '{}'",
                    canonical.display(),
                    root_canonical.display()
                )));
            }
            return Ok(());
        }
        match existing.parent() {
            Some(parent) => existing = parent,
            None => break,
        }
    }
    Err(AgentDockError::Security(format!(
        "could not verify that {} stays inside {}",
        candidate.display(),
        root.display()
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_traversal_variants() {
        for value in [
            "../secret",
            "a/../../secret",
            "..",
            "/etc/passwd",
            "C:\\Windows\\win.ini",
            "C:relative",
            "a\\..\\b",
        ] {
            assert!(safe_relative_any(value).is_err(), "should reject {value}");
        }
    }

    #[test]
    fn accepts_normalized_relative_paths() {
        let cleaned = safe_relative_any("scripts/run.sh").expect("valid");
        assert_eq!(cleaned, PathBuf::from("scripts").join("run.sh"));
        let cleaned = safe_relative_any("./references\\guide.md").expect("valid");
        assert_eq!(cleaned, PathBuf::from("references").join("guide.md"));
    }

    #[test]
    fn safe_join_blocks_escape() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let result = safe_join(tmp.path(), "../outside.txt");
        assert!(matches!(result, Err(AgentDockError::Security(_))));
    }

    #[test]
    fn ensure_within_allows_new_nested_file() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let target = tmp.path().join("new").join("deep").join("file.txt");
        ensure_within(tmp.path(), &target).expect("inside root");
    }
}
