//! Application service facade shared by the desktop host and CLI.
//!
//! It composes domain crates only; no Tauri, React, or CLI-specific types.

pub mod diagnostics;
pub mod service;
pub mod tasks;

pub use service::AgentDock;
pub use tasks::{
    StartTaskRunRequest, TaskAgentInfo, TaskDefinitionRequest, TaskItemState, TaskPermissionMode,
    TaskRunState, TaskRunStatus, TaskService, TaskStatus,
};
