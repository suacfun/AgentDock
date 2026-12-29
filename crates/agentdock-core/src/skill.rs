use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use walkdir::WalkDir;

use crate::error::{AgentDockError, Result};
use crate::models::{InstalledSkill, Scope, SkillFileEntry, SkillLocation};
use crate::plan::sha256_hex;

pub const MAX_SKILL_MD_BYTES: u64 = 5 * 1024 * 1024;
pub const MAX_SKILL_FILE_BYTES: u64 = 25 * 1024 * 1024;
pub const MAX_SKILL_TOTAL_BYTES: u64 = 200 * 1024 * 1024;
pub const MAX_SKILL_FILES: usize = 5_000;
const MAX_FRONTMATTER_BYTES: usize = 256 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SkillMetadata {
    pub name: String,
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub license: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compatibility: Option<String>,
    #[serde(default)]
    pub metadata: BTreeMap<String, Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allowed_tools: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// Unknown/frontmatter fields not covered above, kept as JSON values.
    #[serde(default)]
    pub extra: BTreeMap<String, Value>,
    #[serde(skip)]
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParsedSkill {
    pub metadata: SkillMetadata,
    pub body: String,
    pub raw_frontmatter: Option<Value>,
    pub valid: bool,
    pub warnings: Vec<String>,
}

/// Validate a skill identifier against the Agent Skills naming rule, with the
/// consecutive-hyphen rule from the published specification.
pub fn validate_skill_name(name: &str) -> std::result::Result<(), String> {
    if name.is_empty() {
        return Err("name is empty".into());
    }
    if name.len() > 64 {
        return Err("name is longer than 64 characters".into());
    }
    if name.starts_with('-') || name.ends_with('-') {
        return Err("name must not start or end with a hyphen".into());
    }
    if name.contains("--") {
        return Err("name must not contain consecutive hyphens".into());
    }
    if !name
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
    {
        return Err("name may only contain lowercase letters, digits, and hyphens".into());
    }
    Ok(())
}

/// Parse `SKILL.md` content. The folder name is used as the fallback name,
/// matching Claude Code's behavior, but a warning is recorded.
pub fn parse_skill_markdown(content: &str, folder_name: &str) -> ParsedSkill {
    let mut warnings = Vec::new();
    let mut metadata = SkillMetadata {
        name: folder_name.to_string(),
        ..Default::default()
    };

    let content = content.strip_prefix('\u{feff}').unwrap_or(content);
    let normalized = content.replace("\r\n", "\n");
    let mut lines = normalized.split_inclusive('\n');
    let first = lines.next().unwrap_or_default().trim_end_matches('\n');
    if first.trim_end() != "---" {
        warnings.push("SKILL.md does not start with YAML frontmatter".into());
        return ParsedSkill {
            metadata,
            body: normalized,
            raw_frontmatter: None,
            valid: false,
            warnings,
        };
    }

    let mut yaml = String::new();
    let mut found_end = false;
    let mut rest = String::new();
    let mut consumed = first.len() + 1;
    for line in lines.by_ref() {
        let trimmed = line.trim_end_matches(['\n', '\r']);
        if trimmed == "---" || trimmed == "..." {
            found_end = true;
            consumed += line.len();
            break;
        }
        if yaml.len() + line.len() > MAX_FRONTMATTER_BYTES {
            warnings.push("YAML frontmatter exceeds 256 KiB".into());
            return ParsedSkill {
                metadata,
                body: String::new(),
                raw_frontmatter: None,
                valid: false,
                warnings,
            };
        }
        yaml.push_str(line);
        consumed += line.len();
    }
    if !found_end {
        warnings.push("YAML frontmatter has no closing marker".into());
        return ParsedSkill {
            metadata,
            body: String::new(),
            raw_frontmatter: None,
            valid: false,
            warnings,
        };
    }
    rest.push_str(&normalized[consumed.min(normalized.len())..]);

    let parsed: std::result::Result<Value, _> = serde_yaml::from_str(&yaml);
    let raw = match parsed {
        Ok(Value::Object(map)) => Value::Object(map),
        Ok(_) => {
            warnings.push("YAML frontmatter must be a mapping".into());
            Value::Object(Default::default())
        }
        Err(error) => {
            warnings.push(format!("YAML frontmatter could not be parsed: {error}"));
            Value::Object(Default::default())
        }
    };

    if let Value::Object(map) = &raw {
        let name_present = map.get("name").is_some();
        if let Some(name) = map.get("name") {
            match name {
                Value::String(value) if !value.trim().is_empty() => metadata.name = value.trim().to_string(),
                _ => warnings.push("frontmatter 'name' must be a non-empty string".into()),
            }
        } else {
            warnings.push(format!(
                "frontmatter has no 'name'; using folder name '{folder_name}' (not standard-complete)"
            ));
        }
        if (!name_present || metadata.name != folder_name) && validate_skill_name(&metadata.name).is_err() {
            warnings.push(format!("skill name '{}' is not valid", metadata.name));
        }
        if metadata.name != folder_name {
            warnings.push(format!(
                "skill name '{}' differs from its folder name '{folder_name}'",
                metadata.name
            ));
        }

        match map.get("description") {
            Some(Value::String(value)) if !value.trim().is_empty() => {
                metadata.description = value.trim().to_string();
                if metadata.description.chars().count() > 1024 {
                    warnings.push("description is longer than 1024 characters".into());
                }
            }
            Some(_) => warnings.push("frontmatter 'description' must be a non-empty string".into()),
            None => warnings.push("frontmatter is missing required 'description'".into()),
        }

        metadata.license = optional_string(map.get("license"), "license", &mut warnings);
        metadata.compatibility = optional_string(map.get("compatibility"), "compatibility", &mut warnings);
        if metadata
            .compatibility
            .as_ref()
            .is_some_and(|c| c.chars().count() > 500)
        {
            warnings.push("compatibility is longer than 500 characters".into());
        }
        metadata.allowed_tools = map.get("allowed-tools").cloned();
        metadata.version = optional_string(map.get("version"), "version", &mut warnings);

        if let Some(Value::Object(entries)) = map.get("metadata") {
            metadata.metadata = entries.clone().into_iter().collect();
            if let Some(version) = metadata.metadata.get("version").and_then(Value::as_str)
                && metadata.version.is_none()
            {
                metadata.version = Some(version.to_string());
            }
        } else if map.contains_key("metadata") {
            warnings.push("frontmatter 'metadata' must be a mapping".into());
        }

        const KNOWN: &[&str] = &[
            "name",
            "description",
            "license",
            "compatibility",
            "metadata",
            "allowed-tools",
            "version",
        ];
        for (key, value) in map {
            if !KNOWN.contains(&key.as_str()) {
                metadata.extra.insert(key.clone(), value.clone());
            }
        }
    }

    let name_ok = validate_skill_name(&metadata.name).is_ok();
    let description_ok = !metadata.description.trim().is_empty();
    let yaml_ok = matches!(raw, Value::Object(ref map) if !map.is_empty());
    let valid = name_ok && description_ok && yaml_ok;
    metadata.warnings = warnings.clone();

    ParsedSkill {
        metadata,
        body: rest,
        raw_frontmatter: Some(raw),
        valid,
        warnings,
    }
}

fn optional_string(value: Option<&Value>, field: &str, warnings: &mut Vec<String>) -> Option<String> {
    match value {
        None => None,
        Some(Value::String(text)) if !text.trim().is_empty() => Some(text.trim().to_string()),
        Some(Value::Null) => None,
        Some(_) => {
            warnings.push(format!("frontmatter '{field}' should be a string"));
            None
        }
    }
}

/// Includes Windows junctions and other reparse points.
pub fn is_link(metadata: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // Windows junctions may redirect a scan without reporting a symlink.
        if metadata.file_attributes() & 0x400 != 0 {
            return true;
        }
    }
    metadata.file_type().is_symlink()
}

fn read_bounded(path: &Path, size: u64) -> Result<Vec<u8>> {
    let mut bytes = Vec::with_capacity(size as usize);
    std::fs::File::open(path)
        .and_then(|file| file.take(size + 1).read_to_end(&mut bytes))
        .map_err(|e| AgentDockError::io_path("read", path, e))?;
    if bytes.len() as u64 != size {
        return Err(AgentDockError::Conflict(format!(
            "{} changed size during inspection",
            path.display()
        )));
    }
    Ok(bytes)
}

/// Read and parse `<directory>/SKILL.md`.
pub fn parse_skill_dir(directory: &Path) -> Result<ParsedSkill> {
    let skill_md = directory.join("SKILL.md");
    let metadata =
        std::fs::symlink_metadata(&skill_md).map_err(|e| AgentDockError::io_path("read", &skill_md, e))?;
    if !metadata.is_file() || is_link(&metadata) {
        return Err(AgentDockError::InvalidInput(format!(
            "{} is not a regular file",
            skill_md.display()
        )));
    }
    if metadata.len() > MAX_SKILL_MD_BYTES {
        return Err(AgentDockError::InvalidInput(format!(
            "{} exceeds the 5 MiB SKILL.md limit",
            skill_md.display()
        )));
    }
    let content = String::from_utf8(read_bounded(&skill_md, metadata.len())?)
        .map_err(|_| AgentDockError::InvalidInput(format!("{} is not valid UTF-8", skill_md.display())))?;
    let folder_name = directory
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| {
            AgentDockError::InvalidInput(format!("invalid skill folder name: {}", directory.display()))
        })?;
    Ok(parse_skill_markdown(&content, folder_name))
}

#[derive(Debug, Clone)]
pub struct DirectoryDigest {
    pub content_hash: String,
    pub files: Vec<SkillFileEntry>,
    pub total_bytes: u64,
}

/// Hash a complete skill directory. Paths are sorted and separated by `/` for
/// cross-platform determinism. Symlinks and special files are rejected.
pub fn digest_skill_directory(directory: &Path) -> Result<DirectoryDigest> {
    let metadata =
        std::fs::symlink_metadata(directory).map_err(|e| AgentDockError::io_path("inspect", directory, e))?;
    if !metadata.is_dir() || is_link(&metadata) {
        return Err(AgentDockError::InvalidInput(format!(
            "{} is not a skill directory",
            directory.display()
        )));
    }

    let mut file_paths = Vec::new();
    for entry in WalkDir::new(directory)
        .follow_links(false)
        .max_depth(65)
        .into_iter()
        .filter_entry(|entry| !is_ignored_name(entry.file_name().to_string_lossy().as_ref()))
    {
        let entry = entry.map_err(|e| AgentDockError::Io {
            context: format!("walk {}", directory.display()),
            message: e.to_string(),
        })?;
        let file_type = entry.file_type();
        if entry.depth() > 64 {
            return Err(AgentDockError::Security(
                "skill exceeds the scan depth limit of 64".into(),
            ));
        }
        #[cfg(windows)]
        let linked = is_link(
            &std::fs::symlink_metadata(entry.path())
                .map_err(|e| AgentDockError::io_path("inspect", entry.path(), e))?,
        );
        #[cfg(not(windows))]
        let linked = file_type.is_symlink();
        if linked {
            return Err(AgentDockError::Security(format!(
                "symbolic link inside a skill is not allowed: {}",
                entry.path().display()
            )));
        }
        if file_type.is_dir() {
            continue;
        }
        if !file_type.is_file() {
            return Err(AgentDockError::Security(format!(
                "unsupported file in skill: {}",
                entry.path().display()
            )));
        }
        if file_paths.len() == MAX_SKILL_FILES {
            return Err(AgentDockError::Security(format!(
                "skill exceeds {MAX_SKILL_FILES} files"
            )));
        }
        file_paths.push(entry.path().to_path_buf());
    }
    file_paths.sort_by_key(|path| relative_unix(directory, path));

    let mut files = Vec::with_capacity(file_paths.len());
    let mut total_bytes = 0u64;
    let mut tree_hasher = Sha256::new();

    for path in file_paths {
        let metadata =
            std::fs::symlink_metadata(&path).map_err(|e| AgentDockError::io_path("inspect", &path, e))?;
        if !metadata.is_file() || is_link(&metadata) {
            return Err(AgentDockError::Security(format!(
                "unsafe file while hashing {}",
                path.display()
            )));
        }
        if metadata.len() > MAX_SKILL_FILE_BYTES {
            return Err(AgentDockError::Security(format!(
                "{} exceeds the 25 MiB per-file limit",
                path.display()
            )));
        }
        total_bytes = total_bytes.saturating_add(metadata.len());
        if total_bytes > MAX_SKILL_TOTAL_BYTES {
            return Err(AgentDockError::Security(
                "skill exceeds the 200 MiB total size limit".into(),
            ));
        }
        let bytes = read_bounded(&path, metadata.len())?;
        let relative = relative_unix(directory, &path);
        let file_hash = sha256_hex(&bytes);
        // Stable tree digest: path, NUL, length, file bytes.
        tree_hasher.update(relative.as_bytes());
        tree_hasher.update([0]);
        tree_hasher.update((bytes.len() as u64).to_le_bytes());
        tree_hasher.update(&bytes);
        let executable = is_executable(&metadata);
        files.push(SkillFileEntry {
            relative_path: relative,
            size: bytes.len() as u64,
            sha256: file_hash,
            executable,
        });
    }

    Ok(DirectoryDigest {
        content_hash: hex::encode(tree_hasher.finalize()),
        files,
        total_bytes,
    })
}

fn is_ignored_name(name: &str) -> bool {
    matches!(name, ".git" | "node_modules" | "__pycache__")
}

#[cfg(unix)]
fn is_executable(metadata: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt;
    metadata.permissions().mode() & 0o111 != 0
}

#[cfg(not(unix))]
fn is_executable(_metadata: &std::fs::Metadata) -> bool {
    false
}

fn relative_unix(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/")
}

/// Scan one skill root for all SKILL.md files below it. Does not follow
/// symlinks, and does not modify any file.
pub fn scan_skill_root(location: &SkillLocation, workspace: Option<&Path>) -> Result<Vec<InstalledSkill>> {
    if !location.exists || !location.path.is_dir() {
        return Ok(Vec::new());
    }
    let mut skill_dirs = Vec::new();
    for entry in WalkDir::new(&location.path)
        .follow_links(false)
        .min_depth(1)
        .max_depth(10)
        .into_iter()
        .filter_entry(|entry| {
            let name = entry.file_name().to_string_lossy();
            !is_ignored_name(&name) && name != ".trash"
        })
    {
        let entry = entry.map_err(|e| AgentDockError::Io {
            context: format!("scan {}", location.path.display()),
            message: e.to_string(),
        })?;
        if entry.file_type().is_symlink() {
            continue;
        }
        if entry.file_type().is_file()
            && entry.file_name() == "SKILL.md"
            && let Some(parent) = entry.path().parent()
        {
            skill_dirs.push(parent.to_path_buf());
        }
    }
    skill_dirs.sort();
    skill_dirs.dedup();

    let mut result = Vec::new();
    for directory in skill_dirs {
        result.push(inspect_installed_skill(location, &directory, workspace)?);
    }
    Ok(result)
}

fn inspect_installed_skill(
    location: &SkillLocation,
    directory: &Path,
    workspace: Option<&Path>,
) -> Result<InstalledSkill> {
    let folder_name = directory
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("unknown-skill")
        .to_string();
    let parsed = parse_skill_dir(directory);
    let digest = digest_skill_directory(directory).ok();

    let (metadata, valid, mut warnings) = match parsed {
        Ok(parsed) => (parsed.metadata, parsed.valid, parsed.warnings),
        Err(error) => (
            SkillMetadata {
                name: folder_name.clone(),
                warnings: vec![format!("could not parse SKILL.md: {error}")],
                ..Default::default()
            },
            false,
            Vec::new(),
        ),
    };
    let mut all_warnings = warnings.clone();
    if let Some(parsed_warnings) = metadata.warnings.first()
        && !all_warnings.contains(parsed_warnings)
    {
        all_warnings.extend(metadata.warnings.clone());
    }
    warnings = all_warnings;

    let (content_hash, files_count, size_bytes) = match digest {
        Some(digest) => (Some(digest.content_hash), digest.files.len(), digest.total_bytes),
        None => {
            warnings.push("directory could not be hashed; size/file count are unavailable".into());
            (None, 0, 0)
        }
    };

    let identity = format!(
        "{}|{}|{}|{}",
        location.agent_id,
        location.scope.as_str(),
        directory.display(),
        content_hash.as_deref().unwrap_or("unhashed")
    );
    let id = format!("skill-{}", &sha256_hex(identity.as_bytes())[..16]);

    Ok(InstalledSkill {
        id,
        name: metadata.name.clone(),
        description: metadata.description.clone(),
        version: metadata.version.clone(),
        license: metadata.license.clone(),
        directory: directory.to_path_buf(),
        skill_md_path: directory.join("SKILL.md"),
        agent_id: location.agent_id.clone(),
        scope: location.scope,
        workspace: if location.scope == Scope::Project {
            workspace.map(Path::to_path_buf)
        } else {
            None
        },
        shared_with: location.shared_with.clone(),
        read_only: location.read_only,
        managed: false,
        content_hash,
        valid,
        warnings,
        files_count,
        size_bytes,
        metadata: metadata
            .extra
            .into_iter()
            .chain(metadata.metadata)
            .collect::<BTreeMap<_, _>>(),
    })
}

/// Default trait implementation helper: scan every location and return results.
pub fn scan_skill_locations(
    locations: &[SkillLocation],
    workspace: Option<&Path>,
) -> Result<Vec<InstalledSkill>> {
    let mut all = Vec::new();
    for location in locations {
        all.extend(scan_skill_root(location, workspace)?);
    }
    Ok(all)
}

pub fn read_skill_file(skill_directory: &Path, relative_path: &str) -> Result<String> {
    validate_relative_path(relative_path)?;
    let path = skill_directory.join(relative_path);
    let metadata = std::fs::symlink_metadata(&path).map_err(|e| AgentDockError::io_path("read", &path, e))?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(AgentDockError::Security(format!(
            "refusing to read a non-regular or symlinked skill file: {}",
            path.display()
        )));
    }
    if metadata.len() > 2 * 1024 * 1024 {
        return Err(AgentDockError::InvalidInput(format!(
            "{} exceeds the 2 MiB preview limit",
            path.display()
        )));
    }
    std::fs::read_to_string(&path).map_err(|e| AgentDockError::io_path("read", &path, e))
}

pub fn validate_relative_path(relative_path: &str) -> Result<PathBuf> {
    if relative_path.is_empty() || relative_path.contains('\0') {
        return Err(AgentDockError::InvalidInput("empty or NUL path".into()));
    }
    let path = Path::new(relative_path);
    if path.is_absolute() {
        return Err(AgentDockError::Security(format!(
            "absolute path not allowed: {relative_path}"
        )));
    }
    let mut clean = PathBuf::new();
    for component in path.components() {
        match component {
            std::path::Component::Normal(part) => clean.push(part),
            std::path::Component::CurDir => {}
            _ => {
                return Err(AgentDockError::Security(format!(
                    "path traversal or root component not allowed: {relative_path}"
                )));
            }
        }
    }
    if clean.as_os_str().is_empty() {
        return Err(AgentDockError::InvalidInput("path resolves to nothing".into()));
    }
    Ok(clean)
}

#[cfg(test)]
mod tests {
    use super::*;

    const VALID_SKILL: &str = r#"---
name: sample-skill
description: A useful sample used by tests.
license: MIT
metadata:
  category: test
  version: "1.2.0"
allowed-tools: Read Grep
unknown_vendor_field:
  enabled: true
---

# Sample
Do the thing.
"#;

    #[test]
    fn parses_standard_and_unknown_fields() {
        let parsed = parse_skill_markdown(VALID_SKILL, "sample-skill");
        assert!(parsed.valid, "{:?}", parsed.warnings);
        assert_eq!(parsed.metadata.name, "sample-skill");
        assert_eq!(parsed.metadata.version.as_deref(), Some("1.2.0"));
        assert_eq!(parsed.metadata.license.as_deref(), Some("MIT"));
        assert!(parsed.metadata.extra.contains_key("unknown_vendor_field"));
        assert!(parsed.body.contains("Do the thing."));
    }

    #[test]
    fn missing_description_is_invalid() {
        let parsed = parse_skill_markdown("---\nname: no-description\n---\nbody", "no-description");
        assert!(!parsed.valid);
        assert!(parsed.warnings.iter().any(|w| w.contains("description")));
    }

    #[test]
    fn missing_frontmatter_is_invalid() {
        let parsed = parse_skill_markdown("# Just markdown\n", "plain");
        assert!(!parsed.valid);
        assert!(parsed.warnings.iter().any(|w| w.contains("frontmatter")));
    }

    #[test]
    fn name_falls_back_to_folder_and_warns() {
        let parsed = parse_skill_markdown("---\ndescription: ok\n---\nbody", "folder-name");
        assert_eq!(parsed.metadata.name, "folder-name");
        assert!(parsed.valid);
        assert!(parsed.warnings.iter().any(|w| w.contains("no 'name'")));
    }

    #[test]
    fn validates_names() {
        assert!(validate_skill_name("pdf-tools").is_ok());
        assert!(validate_skill_name("PDF").is_err());
        assert!(validate_skill_name("bad--name").is_err());
        assert!(validate_skill_name("-bad").is_err());
        assert!(validate_skill_name("bad_name").is_err());
    }

    #[test]
    fn hashes_directory_deterministically() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let dir = tmp.path().join("sample");
        std::fs::create_dir_all(dir.join("scripts")).expect("create");
        std::fs::write(dir.join("SKILL.md"), VALID_SKILL).expect("write");
        std::fs::write(dir.join("scripts").join("run.sh"), b"echo hi\n").expect("write");
        let first = digest_skill_directory(&dir).expect("digest");
        let second = digest_skill_directory(&dir).expect("digest");
        assert_eq!(first.content_hash, second.content_hash);
        assert_eq!(first.files.len(), 2);
        assert!(first.files.iter().any(|f| f.relative_path == "scripts/run.sh"));
    }

    #[test]
    fn scans_nested_skill_roots() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let root = tmp.path().join("skills");
        let nested = root.join("category").join("sample-skill");
        std::fs::create_dir_all(&nested).expect("create");
        std::fs::write(nested.join("SKILL.md"), VALID_SKILL).expect("write");
        let location = SkillLocation {
            agent_id: "codex".into(),
            path: root,
            scope: Scope::Global,
            exists: true,
            read_only: false,
            shared_with: vec![],
            install_target: true,
            note: None,
        };
        let skills = scan_skill_root(&location, None).expect("scan");
        assert_eq!(skills.len(), 1);
        assert_eq!(skills[0].name, "sample-skill");
        assert!(skills[0].valid);
        assert_eq!(skills[0].files_count, 1);
    }

    #[test]
    fn rejects_traversal_file_reads() {
        assert!(validate_relative_path("../secret").is_err());
        assert!(validate_relative_path("/etc/passwd").is_err());
    }
}
