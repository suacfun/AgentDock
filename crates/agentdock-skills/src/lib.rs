//! Skill source inspection, local library import, safe install/remove plans,
//! and cross-agent distribution.

pub mod github_search;
pub mod service;
pub mod source;
pub mod types;
pub mod updates;

pub use github_search::{GithubRepository, GithubSearchResponse, search_github_repositories};
pub use service::SkillService;
pub use types::*;
