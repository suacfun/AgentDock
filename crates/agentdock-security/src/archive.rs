use std::collections::BTreeSet;
use std::fs::File;
use std::io::{Read, Write};
use std::path::Path;

use agentdock_core::{AgentDockError, Result};
use serde::{Deserialize, Serialize};
use zip::ZipArchive;

use crate::paths::safe_relative_any;

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveLimits {
    pub max_entries: usize,
    pub max_total_uncompressed_bytes: u64,
    pub max_file_bytes: u64,
    pub max_compression_ratio: u64,
}

impl Default for ArchiveLimits {
    fn default() -> Self {
        Self {
            max_entries: 5_000,
            max_total_uncompressed_bytes: 200 * 1024 * 1024,
            max_file_bytes: 25 * 1024 * 1024,
            max_compression_ratio: 250,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtractionReport {
    pub files_extracted: usize,
    pub dirs_created: usize,
    pub total_bytes: u64,
    pub entries_seen: usize,
}

/// Extract a ZIP archive into an empty/nonexistent destination while rejecting
/// Zip Slip, duplicate normalized names, symlinks, special files, and bombs.
/// Nothing is executed.
pub fn extract_zip_safely(
    archive_path: &Path,
    destination: &Path,
    limits: ArchiveLimits,
) -> Result<ExtractionReport> {
    let file =
        File::open(archive_path).map_err(|e| AgentDockError::io_path("open archive", archive_path, e))?;
    let mut archive = ZipArchive::new(file).map_err(|e| {
        AgentDockError::Security(format!("invalid ZIP archive {}: {e}", archive_path.display()))
    })?;
    std::fs::create_dir_all(destination)
        .map_err(|e| AgentDockError::io_path("create extraction directory", destination, e))?;

    let mut seen = BTreeSet::new();
    let mut files_extracted = 0usize;
    let mut dirs_created = 0usize;
    let mut total_bytes = 0u64;
    let entries_seen = archive.len();

    if entries_seen > limits.max_entries {
        return Err(AgentDockError::Security(format!(
            "ZIP archive has {entries_seen} entries, limit is {}",
            limits.max_entries
        )));
    }

    for index in 0..entries_seen {
        let mut entry = archive
            .by_index(index)
            .map_err(|e| AgentDockError::Security(format!("could not read ZIP entry {index}: {e}")))?;
        let raw_name = entry
            .name()
            .map_err(|e| AgentDockError::Security(format!("ZIP entry {index} has an invalid name: {e}")))?
            .to_string();
        let relative = safe_relative_any(&raw_name)?;
        let normalized = relative.to_string_lossy().replace('\\', "/");
        if !seen.insert(normalized.clone()) {
            return Err(AgentDockError::Security(format!(
                "ZIP contains duplicate path after normalization: {normalized}"
            )));
        }

        if let Some(mode) = entry.unix_mode() {
            let kind = mode & 0o170000;
            if kind == 0o120000 {
                return Err(AgentDockError::Security(format!(
                    "ZIP contains a symbolic link: {raw_name}"
                )));
            }
            if kind != 0 && kind != 0o100000 && kind != 0o040000 {
                return Err(AgentDockError::Security(format!(
                    "ZIP contains a special file: {raw_name}"
                )));
            }
        }

        let target = destination.join(&relative);
        // Also guard against unusual platform normalization differences.
        if !target.starts_with(destination) {
            return Err(AgentDockError::Security(format!(
                "ZIP entry escapes extraction root: {raw_name}"
            )));
        }

        if entry.is_dir() {
            std::fs::create_dir_all(&target)
                .map_err(|e| AgentDockError::io_path("create extracted directory", &target, e))?;
            dirs_created += 1;
            continue;
        }

        let declared_size = entry.size();
        if declared_size > limits.max_file_bytes {
            return Err(AgentDockError::Security(format!(
                "ZIP entry {raw_name} is {declared_size} bytes; per-file limit is {}",
                limits.max_file_bytes
            )));
        }
        total_bytes = total_bytes.saturating_add(declared_size);
        if total_bytes > limits.max_total_uncompressed_bytes {
            return Err(AgentDockError::Security(format!(
                "ZIP exceeds the {} byte uncompressed limit",
                limits.max_total_uncompressed_bytes
            )));
        }
        let compressed = entry.compressed_size();
        if declared_size > 1024 * 1024
            && compressed > 0
            && declared_size / compressed > limits.max_compression_ratio
        {
            return Err(AgentDockError::Security(format!(
                "ZIP entry {raw_name} has a suspicious compression ratio ({declared_size}/{compressed})"
            )));
        }

        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| AgentDockError::io_path("create extracted directory", parent, e))?;
        }
        let mut output = File::create(&target)
            .map_err(|e| AgentDockError::io_path("create extracted file", &target, e))?;
        let mut limited = (&mut entry).take(limits.max_file_bytes + 1);
        let written = std::io::copy(&mut limited, &mut output)
            .map_err(|e| AgentDockError::io_path("extract file", &target, e))?;
        output
            .flush()
            .map_err(|e| AgentDockError::io_path("flush extracted file", &target, e))?;
        if written > limits.max_file_bytes {
            return Err(AgentDockError::Security(format!(
                "ZIP entry {raw_name} exceeds the per-file limit while extracting"
            )));
        }
        if written != declared_size {
            return Err(AgentDockError::Security(format!(
                "ZIP entry {raw_name} declared {declared_size} bytes but produced {written}"
            )));
        }

        #[cfg(unix)]
        if let Some(mode) = entry.unix_mode() {
            use std::os::unix::fs::PermissionsExt;
            let mut permissions = output
                .metadata()
                .map_err(|e| AgentDockError::io_path("inspect extracted file", &target, e))?
                .permissions();
            let clean_mode = if mode & 0o111 != 0 { 0o755 } else { 0o644 };
            permissions.set_mode(clean_mode);
            let _ = std::fs::set_permissions(&target, permissions);
        }

        files_extracted += 1;
    }

    Ok(ExtractionReport {
        files_extracted,
        dirs_created,
        total_bytes,
        entries_seen,
    })
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;
    use zip::ZipWriter;
    use zip::write::SimpleFileOptions;

    fn make_zip(path: &Path, entries: &[(&str, &[u8])]) -> Result<()> {
        let file = File::create(path).map_err(|e| AgentDockError::io_path("create zip", path, e))?;
        let mut writer = ZipWriter::new(file);
        let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        for (name, bytes) in entries {
            writer
                .start_file(*name, options)
                .map_err(|e| AgentDockError::Security(format!("zip start_file: {e}")))?;
            writer
                .write_all(bytes)
                .map_err(|e| AgentDockError::io_path("zip write", path, e))?;
        }
        writer
            .finish()
            .map_err(|e| AgentDockError::Security(format!("zip finish: {e}")))?;
        Ok(())
    }

    #[test]
    fn extracts_normal_archive() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let archive = tmp.path().join("ok.zip");
        make_zip(
            &archive,
            &[("skill/SKILL.md", b"hello"), ("skill/scripts/run.sh", b"echo ok")],
        )
        .expect("zip");
        let out = tmp.path().join("out");
        let report = extract_zip_safely(&archive, &out, ArchiveLimits::default()).expect("extract");
        assert_eq!(report.files_extracted, 2);
        assert_eq!(std::fs::read(out.join("skill/SKILL.md")).expect("read"), b"hello");
    }

    #[test]
    fn rejects_zip_slip() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let archive = tmp.path().join("evil.zip");
        make_zip(&archive, &[("../escaped.txt", b"evil")]).expect("zip");
        let result = extract_zip_safely(&archive, &tmp.path().join("out"), ArchiveLimits::default());
        assert!(matches!(result, Err(AgentDockError::Security(_))));
        assert!(!tmp.path().join("escaped.txt").exists());
    }

    #[test]
    fn rejects_more_entries_than_limit() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let archive = tmp.path().join("many.zip");
        make_zip(&archive, &[("a", b"1"), ("b", b"2"), ("c", b"3")]).expect("zip");
        let limits = ArchiveLimits {
            max_entries: 2,
            ..Default::default()
        };
        let result = extract_zip_safely(&archive, &tmp.path().join("out"), limits);
        assert!(matches!(result, Err(AgentDockError::Security(_))));
    }
}
