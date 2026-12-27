//! Path validation, safe archive extraction, and static security scanning.
//!
//! Nothing in this crate executes content from a skill. Findings are evidence,
//! not a guarantee that a resource is safe.

pub mod archive;
pub mod paths;
pub mod scanner;

pub use archive::{ArchiveLimits, ExtractionReport, extract_zip_safely};
pub use paths::{ensure_within, safe_join, safe_relative, safe_relative_any};
pub use scanner::{rules_version, scan_directory, scan_text};
