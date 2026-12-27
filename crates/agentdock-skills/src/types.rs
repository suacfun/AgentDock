use std::path::PathBuf;

use agentdock_core::models::Scope;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum SkillSourceInput {
    #[serde(rename = "local")]
    Local { path: String },
    #[serde(rename = "zip")]
    Zip { path: String },
    #[serde(rename = "github")]
    GitHub {
        url: String,
        #[serde(default)]
        git_ref: Option<String>,
        #[serde(default)]
        subdir: Option<String>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillCandidate {
    /// Stable within one inspection: relative path of the skill directory.
    pub id: String,
    pub name: String,
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version_label: Option<String>,
    pub relative_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_hash: Option<String>,
    pub file_count: usize,
    pub size_bytes: u64,
    pub valid: bool,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceInspection {
    pub inspection_id: String,
    pub source_kind: String,
    pub source_display: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub git_ref: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit_sha: Option<String>,
    pub candidates: Vec<SkillCandidate>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct CandidateRecord {
    pub public: SkillCandidate,
    pub directory: PathBuf,
}

#[derive(Debug, Clone)]
pub struct InspectionRecord {
    pub id: String,
    pub source_kind: String,
    pub source_display: String,
    pub source_url: Option<String>,
    pub source_path: Option<String>,
    pub git_ref: Option<String>,
    pub commit_sha: Option<String>,
    pub staging_dir: Option<PathBuf>,
    pub candidates: Vec<CandidateRecord>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillInstallPlanRequest {
    pub inspection_id: String,
    pub candidate_ids: Vec<String>,
    pub agent_ids: Vec<String>,
    pub scope: Scope,
    #[serde(default)]
    pub workspace: Option<PathBuf>,
    #[serde(default)]
    pub overwrite: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillRemovePlanRequest {
    pub skill_name: String,
    #[serde(default)]
    pub content_hash: Option<String>,
    /// `None` means all active managed installations of this skill.
    #[serde(default)]
    pub agent_ids: Option<Vec<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillDistributionRequest {
    pub skill_name: String,
    pub content_hash: String,
    pub agent_ids: Vec<String>,
    pub scope: Scope,
    #[serde(default)]
    pub workspace: Option<PathBuf>,
    #[serde(default)]
    pub overwrite: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillScanRequest {
    pub directory: PathBuf,
    #[serde(default)]
    pub workspace: Option<PathBuf>,
}
