//! Application service facade shared by the desktop host and CLI.
//!
//! It composes domain crates only; no Tauri, React, or CLI-specific types.

pub mod diagnostics;
pub mod manager;
pub mod service;
mod task_output;
pub mod tasks;

pub use manager::{ManagerPlan, ManagerPlanRequest, ManagerProvider, ManagerProviderInfo};
pub use service::AgentDock;
pub use tasks::{
    StartTaskRunRequest, TaskAgentInfo, TaskDefinitionRequest, TaskItemState, TaskPermissionMode,
    TaskRunState, TaskRunStatus, TaskRunSummary, TaskService, TaskStatus,
};
