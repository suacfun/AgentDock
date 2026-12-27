use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use agentdock_core::{AgentDockError, Result};
use agentdock_security::{ArchiveLimits, extract_zip_safely, safe_relative_any};
use reqwest::blocking::{Client, Response};
use serde_json::Value;
use url::Url;

use crate::types::CandidateRecord;

const MAX_ARCHIVE_BYTES: u64 = 100 * 1024 * 1024;
const MAX_SKILL_DEPTH: usize = 10;
const IGNORED_DIRS: &[&str] = &[".git", "node_modules", "__pycache__", ".trash"];

pub(crate) fn candidate_from_dir(directory: &Path, base: &Path, commit_sha: Option<&str>) -> CandidateRecord {
    let relative = directory
        .strip_prefix(base)
        .unwrap_or(directory)
        .to_string_lossy()
        .replace('\\', "/");
    let relative_path = if relative.is_empty() {
        ".".to_string()
    } else {
        relative.clone()
    };
    let folder_name = directory
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("unknown-skill")
        .to_string();

    let (mut warnings, mut name, description, version, valid_parse) =
        match agentdock_core::skill::parse_skill_dir(directory) {
            Ok(parsed) => (
                parsed.warnings,
                parsed.metadata.name,
                parsed.metadata.description,
                parsed.metadata.version,
                parsed.valid,
            ),
            Err(error) => (
                vec![format!("could not parse SKILL.md: {error}")],
                folder_name.clone(),
                String::new(),
                None,
                false,
            ),
        };

    let digest = agentdock_core::skill::digest_skill_directory(directory);
    let (content_hash, file_count, size_bytes, digest_ok) = match digest {
        Ok(digest) => (
            Some(digest.content_hash),
            digest.files.len(),
            digest.total_bytes,
            true,
        ),
        Err(error) => {
            warnings.push(format!("skill directory could not be hashed: {error}"));
            (None, 0, 0, false)
        }
    };

    if name.trim().is_empty() {
        name = folder_name.clone();
    }
    let mut version_label = version;
    if version_label.is_none()
        && let Some(sha) = commit_sha
    {
        version_label = Some(format!("commit {}", short_sha(sha)));
    }
    if let Err(error) = agentdock_core::skill::validate_skill_name(&name) {
        warnings.push(format!("invalid skill name: {error}"));
    }
    if description.trim().is_empty() {
        // Missing description is already a parse warning; keep the candidate
        // visible so the UI can explain why it cannot be installed.
        if !warnings.iter().any(|w| w.contains("description")) {
            warnings.push("missing required description".into());
        }
    }

    let valid = valid_parse && digest_ok && !description.trim().is_empty();
    CandidateRecord {
        public: crate::types::SkillCandidate {
            id: relative_path.clone(),
            name,
            description,
            version_label,
            relative_path,
            content_hash,
            file_count,
            size_bytes,
            valid,
            warnings,
        },
        directory: directory.to_path_buf(),
    }
}

fn short_sha(sha: &str) -> String {
    sha.chars().take(12).collect()
}

/// Find skill directories under a source root. A directory containing
/// SKILL.md is treated as a complete skill and not searched further, so bundled
/// reference examples are not offered as separate installable skills.
pub(crate) fn find_skill_directories(base: &Path) -> Result<Vec<PathBuf>> {
    let metadata =
        std::fs::symlink_metadata(base).map_err(|e| AgentDockError::io_path("inspect source", base, e))?;
    if !metadata.is_dir() || metadata.file_type().is_symlink() {
        return Err(AgentDockError::InvalidInput(format!(
            "skill source is not a directory: {}",
            base.display()
        )));
    }
    let mut found = Vec::new();
    walk_for_skills(base, 0, &mut found)?;
    found.sort();
    found.dedup();
    Ok(found)
}

fn walk_for_skills(dir: &Path, depth: usize, found: &mut Vec<PathBuf>) -> Result<()> {
    if depth > MAX_SKILL_DEPTH {
        return Ok(());
    }
    let skill_md = dir.join("SKILL.md");
    match std::fs::symlink_metadata(&skill_md) {
        Ok(metadata) if metadata.is_file() && !metadata.file_type().is_symlink() => {
            found.push(dir.to_path_buf());
            return Ok(());
        }
        _ => {}
    }
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if depth == 0 => {
            return Err(AgentDockError::io_path("read source directory", dir, error));
        }
        Err(_) => return Ok(()),
    };
    let mut children = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if IGNORED_DIRS.contains(&name.as_str()) {
            continue;
        }
        let file_type = match entry.file_type() {
            Ok(file_type) => file_type,
            Err(_) => continue,
        };
        if file_type.is_dir() && !file_type.is_symlink() {
            children.push(entry.path());
        }
    }
    children.sort();
    for child in children {
        walk_for_skills(&child, depth + 1, found)?;
    }
    Ok(())
}

/// Extract a ZIP to staging and return the directory that should be treated as
/// the source root. A single top-level archive directory (as produced by GitHub
/// zipballs) is unwrapped.
pub(crate) fn extract_archive_to_staging(zip_path: &Path, staging_dir: &Path) -> Result<PathBuf> {
    let root = staging_dir.join("root");
    extract_zip_safely(zip_path, &root, ArchiveLimits::default())?;
    Ok(select_archive_base(&root))
}

fn select_archive_base(root: &Path) -> PathBuf {
    let entries = match std::fs::read_dir(root) {
        Ok(entries) => entries.flatten().collect::<Vec<_>>(),
        Err(_) => return root.to_path_buf(),
    };
    if entries.len() == 1
        && !root.join("SKILL.md").is_file()
        && let Some(entry) = entries.first()
        && entry.file_type().map(|t| t.is_dir()).unwrap_or(false)
    {
        return entry.path();
    }
    root.to_path_buf()
}

#[derive(Debug, Clone)]
pub(crate) struct ParsedGithubSource {
    pub owner: String,
    pub repo: String,
    pub git_ref: Option<String>,
    pub subdir: Option<String>,
}

pub(crate) fn parse_github_source(
    url_text: &str,
    git_ref_override: Option<&str>,
    subdir_override: Option<&str>,
) -> Result<ParsedGithubSource> {
    let url = Url::parse(url_text.trim())
        .map_err(|error| AgentDockError::InvalidInput(format!("invalid GitHub URL: {error}")))?;
    if url.scheme() != "https" {
        return Err(AgentDockError::InvalidInput(
            "GitHub URL must use https://".into(),
        ));
    }
    let host = url.host_str().unwrap_or_default().to_ascii_lowercase();
    if host != "github.com" && host != "www.github.com" {
        return Err(AgentDockError::Unsupported(
            "v0.1 imports GitHub repositories only; other Git hosts are not verified".into(),
        ));
    }
    let segments: Vec<String> = url
        .path_segments()
        .map(|segments| segments.filter(|s| !s.is_empty()).map(str::to_string).collect())
        .unwrap_or_default();
    if segments.len() < 2 {
        return Err(AgentDockError::InvalidInput(
            "GitHub URL must contain an owner and repository".into(),
        ));
    }
    let owner = segments[0].clone();
    let repo = segments[1].trim_end_matches(".git").to_string();
    if !valid_github_name(&owner) || !valid_github_name(&repo) {
        return Err(AgentDockError::InvalidInput(
            "GitHub owner or repository name contains invalid characters".into(),
        ));
    }
    let mut git_ref = git_ref_override.map(str::to_string);
    let mut subdir = subdir_override.map(str::to_string);
    if segments.len() > 2 {
        match segments[2].as_str() {
            "tree" => {
                if segments.len() >= 4 && git_ref.is_none() {
                    git_ref = Some(segments[3].clone());
                }
                if segments.len() > 4 && subdir.is_none() {
                    subdir = Some(segments[4..].join("/")).map(|s| s.trim_matches('/').to_string());
                }
            }
            _ => {
                return Err(AgentDockError::Unsupported(
                    "use a repository URL or a /tree/<ref>/<subdirectory> URL".into(),
                ));
            }
        }
    }
    let subdir = match subdir {
        Some(value) if !value.trim().is_empty() => {
            let normalized = value.trim().replace('\\', "/");
            let safe = safe_relative_any(&normalized)?;
            Some(safe.to_string_lossy().replace('\\', "/"))
        }
        _ => None,
    };
    Ok(ParsedGithubSource {
        owner,
        repo,
        git_ref: git_ref.filter(|s| !s.trim().is_empty()),
        subdir,
    })
}

fn valid_github_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 100
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        && name != "."
        && name != ".."
}

pub(crate) struct GithubPrepared {
    pub base_dir: PathBuf,
    pub source_url: String,
    pub git_ref: String,
    pub commit_sha: String,
}

fn github_api_url(segments: &[&str]) -> Result<Url> {
    let mut url = Url::parse("https://api.github.com")
        .map_err(|error| AgentDockError::InvalidInput(format!("invalid API base URL: {error}")))?;
    {
        let mut path = url
            .path_segments_mut()
            .map_err(|_| AgentDockError::InvalidInput("GitHub API URL cannot have a path".into()))?;
        path.pop_if_empty();
        for segment in segments {
            path.push(segment);
        }
    }
    Ok(url)
}

fn github_error(response: Response, context: &str) -> AgentDockError {
    let status = response.status();
    let remaining = response
        .headers()
        .get("x-ratelimit-remaining")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let reset = response
        .headers()
        .get("x-ratelimit-reset")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<i64>().ok());
    let body = response.text().unwrap_or_default();
    let summary = body.chars().take(300).collect::<String>();
    if status.as_u16() == 401 {
        return AgentDockError::Authentication(format!("{context}: GitHub authentication failed"));
    }
    if status.as_u16() == 404 {
        return AgentDockError::NotFound(format!("{context}: repository or reference was not found"));
    }
    if (status.as_u16() == 403 || status.as_u16() == 429) && remaining.as_deref() == Some("0") {
        let reset_text = reset
            .and_then(|epoch| chrono::DateTime::from_timestamp(epoch, 0))
            .map(|time| time.to_rfc3339())
            .unwrap_or_else(|| "later".into());
        return AgentDockError::Network(format!(
            "{context}: GitHub API rate limit exceeded; unauthenticated requests reset at {reset_text}. Private repositories are not supported in v0.1."
        ));
    }
    AgentDockError::Network(format!("{context}: GitHub returned HTTP {status}: {summary}"))
}

fn github_get_json(client: &Client, url: Url, context: &str) -> Result<Value> {
    let response = client
        .get(url.clone())
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .send()
        .map_err(|error| AgentDockError::Network(format!("{context}: {error}")))?;
    if !response.status().is_success() {
        return Err(github_error(response, context));
    }
    response
        .json::<Value>()
        .map_err(|error| AgentDockError::Network(format!("{context}: invalid JSON response: {error}")))
}

/// Resolve ref/default branch/commit, download a zipball, safely extract it,
/// and optionally narrow to a subdirectory. The caller owns staging cleanup.
pub(crate) fn prepare_github_source(
    client: &Client,
    parsed: &ParsedGithubSource,
    staging_dir: &Path,
) -> Result<GithubPrepared> {
    std::fs::create_dir_all(staging_dir)
        .map_err(|e| AgentDockError::io_path("create staging directory", staging_dir, e))?;

    let repo_url = github_api_url(&["repos", &parsed.owner, &parsed.repo])?;
    let repo_json = github_get_json(client, repo_url, "fetch GitHub repository metadata")?;
    if repo_json.get("private").and_then(Value::as_bool).unwrap_or(false) {
        return Err(AgentDockError::Unsupported(
            "private GitHub repositories require credentialed access, which is not implemented in v0.1"
                .into(),
        ));
    }
    let default_branch = repo_json
        .get("default_branch")
        .and_then(Value::as_str)
        .unwrap_or("main")
        .to_string();
    let resolved_ref = parsed.git_ref.clone().unwrap_or_else(|| default_branch.clone());

    let commit_url = github_api_url(&["repos", &parsed.owner, &parsed.repo, "commits", &resolved_ref])?;
    let commit_json = github_get_json(client, commit_url, "resolve GitHub ref")?;
    let commit_sha = commit_json
        .get("sha")
        .and_then(Value::as_str)
        .ok_or_else(|| AgentDockError::Network("GitHub commit response did not include a SHA".into()))?
        .to_string();

    let zip_url = github_api_url(&["repos", &parsed.owner, &parsed.repo, "zipball", &commit_sha])?;
    let response = client
        .get(zip_url)
        .header("Accept", "application/vnd.github+json")
        .send()
        .map_err(|error| AgentDockError::Network(format!("download GitHub archive: {error}")))?;
    if !response.status().is_success() {
        return Err(github_error(response, "download GitHub archive"));
    }
    if let Some(length) = response.content_length()
        && length > MAX_ARCHIVE_BYTES
    {
        return Err(AgentDockError::Security(format!(
            "GitHub archive is {length} bytes; limit is {MAX_ARCHIVE_BYTES}"
        )));
    }
    let archive_path = staging_dir.join("source.zip");
    let mut file = File::create(&archive_path)
        .map_err(|e| AgentDockError::io_path("create downloaded archive", &archive_path, e))?;
    let mut limited = response.take(MAX_ARCHIVE_BYTES + 1);
    let mut buffer = [0u8; 64 * 1024];
    let mut total = 0u64;
    loop {
        let read = limited
            .read(&mut buffer)
            .map_err(|error| AgentDockError::Network(format!("read GitHub archive: {error}")))?;
        if read == 0 {
            break;
        }
        total += read as u64;
        if total > MAX_ARCHIVE_BYTES {
            return Err(AgentDockError::Security(format!(
                "GitHub archive exceeds the {MAX_ARCHIVE_BYTES} byte download limit"
            )));
        }
        file.write_all(&buffer[..read])
            .map_err(|e| AgentDockError::io_path("write downloaded archive", &archive_path, e))?;
    }
    file.flush()
        .map_err(|e| AgentDockError::io_path("flush downloaded archive", &archive_path, e))?;
    drop(file);

    let mut base_dir = extract_archive_to_staging(&archive_path, staging_dir)?;
    if let Some(subdir) = &parsed.subdir {
        let joined = base_dir.join(subdir);
        if !joined.starts_with(&base_dir) {
            return Err(AgentDockError::Security(format!(
                "GitHub subdirectory escapes the repository root: {subdir}"
            )));
        }
        if !joined.is_dir() {
            return Err(AgentDockError::NotFound(format!(
                "GitHub repository subdirectory does not exist at {}: {subdir}",
                resolved_ref
            )));
        }
        base_dir = joined;
    }
    Ok(GithubPrepared {
        base_dir,
        source_url: format!("https://github.com/{}/{}", parsed.owner, parsed.repo),
        git_ref: resolved_ref,
        commit_sha,
    })
}

/// Inspect a local ZIP path with a caller-supplied staging directory. The
/// staging dir is removed on error.
pub(crate) fn extract_zip_to_staging(zip_path: &Path, staging_dir: &Path) -> Result<PathBuf> {
    if !zip_path.is_file() {
        return Err(AgentDockError::NotFound(format!(
            "ZIP file not found: {}",
            zip_path.display()
        )));
    }
    let length = std::fs::metadata(zip_path)
        .map_err(|e| AgentDockError::io_path("inspect ZIP", zip_path, e))?
        .len();
    if length > MAX_ARCHIVE_BYTES {
        return Err(AgentDockError::Security(format!(
            "ZIP file is {length} bytes; limit is {MAX_ARCHIVE_BYTES}"
        )));
    }
    std::fs::create_dir_all(staging_dir)
        .map_err(|e| AgentDockError::io_path("create staging directory", staging_dir, e))?;
    extract_archive_to_staging(zip_path, staging_dir)
}

pub(crate) fn ignored_dir_name(name: &str) -> bool {
    IGNORED_DIRS.contains(&name)
}

/// Best-effort cleanup of staging directories older than 24 hours.
pub(crate) fn cleanup_old_staging(staging_root: &Path) {
    let Ok(entries) = std::fs::read_dir(staging_root) else {
        return;
    };
    let now = std::time::SystemTime::now();
    for entry in entries.flatten() {
        if !entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
            continue;
        }
        let Ok(metadata) = entry.metadata() else {
            continue;
        };
        let Ok(modified) = metadata.modified() else {
            continue;
        };
        if now.duration_since(modified).unwrap_or(Duration::ZERO) > Duration::from_secs(24 * 3600) {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}
