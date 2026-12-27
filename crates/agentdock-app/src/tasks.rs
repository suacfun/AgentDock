use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Instant;

use agentdock_core::{AgentDockError, Result};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

const MAX_TASKS: usize = 8;
const MAX_OUTPUT_CHARS: usize = 120_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TaskPermissionMode {
    ReadOnly,
    WorkspaceWrite,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TaskStatus {
    Pending,
    Running,
    Completed,
    Failed,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskAgentInfo {
    pub agent_id: String,
    pub display_name: String,
    pub available: bool,
    pub cli_path: Option<String>,
    pub reason_code: Option<String>,
}

#[derive(Debug, Clone)]
pub(crate) struct TaskAgentRuntime {
    pub agent_id: String,
    pub display_name: String,
    pub program: PathBuf,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskDefinitionRequest {
    pub title: String,
    pub domain: String,
    pub agent_id: String,
    pub prompt: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartTaskRunRequest {
    pub goal: String,
    pub workspace: String,
    pub permission_mode: TaskPermissionMode,
    pub tasks: Vec<TaskDefinitionRequest>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskItemState {
    pub id: String,
    pub title: String,
    pub domain: String,
    pub agent_id: String,
    pub agent_name: String,
    pub prompt: String,
    pub status: TaskStatus,
    pub output: String,
    pub output_truncated: bool,
    pub error: Option<String>,
    pub exit_code: Option<i32>,
    pub started_at: Option<DateTime<Utc>>,
    pub finished_at: Option<DateTime<Utc>>,
    pub duration_ms: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TaskRunStatus {
    Running,
    Completed,
    Failed,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskRunState {
    pub id: String,
    pub goal: String,
    pub workspace: String,
    pub permission_mode: TaskPermissionMode,
    pub status: TaskRunStatus,
    pub created_at: DateTime<Utc>,
    pub finished_at: Option<DateTime<Utc>>,
    pub tasks: Vec<TaskItemState>,
}

struct TaskExecution {
    index: usize,
    runtime: TaskAgentRuntime,
    workspace: PathBuf,
    wrapped_prompt: String,
    permission: TaskPermissionMode,
}

#[derive(Clone, Default)]
pub struct TaskService {
    runs: Arc<Mutex<Vec<TaskRunState>>>,
}

impl TaskService {
    pub fn new() -> Self {
        Self::default()
    }

    fn lock_runs(&self) -> std::sync::MutexGuard<'_, Vec<TaskRunState>> {
        self.runs.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn list_runs(&self) -> Vec<TaskRunState> {
        let mut runs = self.lock_runs().clone();
        runs.sort_by_key(|run| std::cmp::Reverse(run.created_at));
        runs
    }

    pub fn get_run(&self, run_id: &str) -> Result<TaskRunState> {
        self.lock_runs()
            .iter()
            .find(|run| run.id == run_id)
            .cloned()
            .ok_or_else(|| AgentDockError::NotFound(format!("task run '{run_id}' was not found")))
    }

    pub(crate) fn start_run(
        &self,
        request: StartTaskRunRequest,
        runtimes: &BTreeMap<String, TaskAgentRuntime>,
    ) -> Result<TaskRunState> {
        let goal = request.goal.trim().to_string();
        if goal.is_empty() {
            return Err(AgentDockError::InvalidInput(
                "the overall task goal is empty".into(),
            ));
        }
        if request.tasks.is_empty() {
            return Err(AgentDockError::InvalidInput("add at least one task".into()));
        }
        if request.tasks.len() > MAX_TASKS {
            return Err(AgentDockError::InvalidInput(format!(
                "a single run supports at most {MAX_TASKS} concurrent tasks"
            )));
        }
        let workspace = PathBuf::from(request.workspace.trim());
        if workspace.as_os_str().is_empty() || !workspace.is_dir() {
            return Err(AgentDockError::InvalidInput(
                "the task workspace directory does not exist".into(),
            ));
        }

        let now = Utc::now();
        let run_id = format!("taskrun-{}", Uuid::new_v4().simple());
        let mut executions = Vec::new();
        let mut states = Vec::new();
        for (index, task) in request.tasks.iter().enumerate() {
            let title = task.title.trim().to_string();
            let domain = task.domain.trim().to_string();
            let prompt = task.prompt.trim().to_string();
            if title.is_empty() {
                return Err(AgentDockError::InvalidInput(format!(
                    "task {} has no title",
                    index + 1
                )));
            }
            if domain.is_empty() {
                return Err(AgentDockError::InvalidInput(format!(
                    "task '{title}' has no domain"
                )));
            }
            if prompt.is_empty() {
                return Err(AgentDockError::InvalidInput(format!(
                    "task '{title}' has no prompt"
                )));
            }
            let runtime = runtimes.get(&task.agent_id).cloned().ok_or_else(|| {
                AgentDockError::InvalidInput(format!(
                    "agent '{}' for task '{}' has no runnable CLI",
                    task.agent_id, title
                ))
            })?;
            let wrapped_prompt = wrapped_prompt(
                &goal,
                &title,
                &domain,
                &prompt,
                &workspace,
                request.permission_mode,
            );
            states.push(TaskItemState {
                id: format!("task-{}", Uuid::new_v4().simple()),
                title,
                domain,
                agent_id: runtime.agent_id.clone(),
                agent_name: runtime.display_name.clone(),
                prompt,
                status: TaskStatus::Pending,
                output: String::new(),
                output_truncated: false,
                error: None,
                exit_code: None,
                started_at: None,
                finished_at: None,
                duration_ms: None,
            });
            executions.push(TaskExecution {
                index,
                runtime,
                workspace: workspace.clone(),
                wrapped_prompt,
                permission: request.permission_mode,
            });
        }

        let state = TaskRunState {
            id: run_id.clone(),
            goal,
            workspace: workspace.to_string_lossy().to_string(),
            permission_mode: request.permission_mode,
            status: TaskRunStatus::Running,
            created_at: now,
            finished_at: None,
            tasks: states,
        };
        {
            let mut runs = self.lock_runs();
            runs.push(state.clone());
            if runs.len() > 30 {
                let remove_count = runs.len() - 30;
                let mut removed = 0;
                runs.retain(|run| {
                    if removed < remove_count && run.status != TaskRunStatus::Running {
                        removed += 1;
                        false
                    } else {
                        true
                    }
                });
            }
        }
        for execution in executions {
            let service = self.clone();
            let run_id = run_id.clone();
            thread::spawn(move || service.execute_task(run_id, execution));
        }
        Ok(state)
    }

    fn execute_task(&self, run_id: String, execution: TaskExecution) {
        let index = execution.index;
        let started = Instant::now();
        self.update_task(&run_id, index, |task| {
            task.status = TaskStatus::Running;
            task.started_at = Some(Utc::now());
        });

        let mut command = build_agent_command(
            &execution.runtime,
            &execution.workspace,
            &execution.wrapped_prompt,
            execution.permission,
        );
        command
            .current_dir(&execution.workspace)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x0800_0000);
        }

        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(error) => {
                self.finish_task(
                    &run_id,
                    index,
                    TaskStatus::Failed,
                    None,
                    Some(format!("failed to start CLI: {error}")),
                    started.elapsed().as_millis() as u64,
                );
                return;
            }
        };
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();
        let mut readers = Vec::new();
        if let Some(stdout) = stdout {
            let service = self.clone();
            let run_id_reader = run_id.clone();
            readers.push(thread::spawn(move || {
                service.read_output(run_id_reader, index, stdout);
            }));
        }
        if let Some(stderr) = stderr {
            let service = self.clone();
            let run_id_reader = run_id.clone();
            readers.push(thread::spawn(move || {
                service.read_output(run_id_reader, index, stderr);
            }));
        }
        let status = child.wait();
        for reader in readers {
            let _ = reader.join();
        }
        let duration = started.elapsed().as_millis() as u64;
        match status {
            Ok(status) => {
                let code = status.code();
                self.finish_task(
                    &run_id,
                    index,
                    if status.success() {
                        TaskStatus::Completed
                    } else {
                        TaskStatus::Failed
                    },
                    code,
                    if status.success() {
                        None
                    } else {
                        Some(format!("CLI exited with code {}", code.unwrap_or(-1)))
                    },
                    duration,
                );
            }
            Err(error) => self.finish_task(
                &run_id,
                index,
                TaskStatus::Failed,
                None,
                Some(format!("wait for CLI failed: {error}")),
                duration,
            ),
        }
    }

    fn read_output<R: Read>(&self, run_id: String, index: usize, mut reader: R) {
        let mut buffer = [0_u8; 4096];
        loop {
            match reader.read(&mut buffer) {
                Ok(0) => break,
                Ok(count) => {
                    let text = String::from_utf8_lossy(&buffer[..count]);
                    self.append_output(&run_id, index, &text);
                }
                Err(_) => break,
            }
        }
    }

    fn append_output(&self, run_id: &str, index: usize, text: &str) {
        let mut runs = self.lock_runs();
        let Some(task) = runs
            .iter_mut()
            .find(|run| run.id == run_id)
            .and_then(|run| run.tasks.get_mut(index))
        else {
            return;
        };
        let remaining = MAX_OUTPUT_CHARS.saturating_sub(task.output.chars().count());
        if remaining == 0 {
            task.output_truncated = true;
            return;
        }
        if text.chars().count() > remaining {
            task.output.extend(text.chars().take(remaining));
            task.output_truncated = true;
        } else {
            task.output.push_str(text);
        }
    }

    fn update_task<F>(&self, run_id: &str, index: usize, update: F)
    where
        F: FnOnce(&mut TaskItemState),
    {
        let mut runs = self.lock_runs();
        if let Some(task) = runs
            .iter_mut()
            .find(|run| run.id == run_id)
            .and_then(|run| run.tasks.get_mut(index))
        {
            update(task);
        }
    }

    fn finish_task(
        &self,
        run_id: &str,
        index: usize,
        status: TaskStatus,
        exit_code: Option<i32>,
        error: Option<String>,
        duration_ms: u64,
    ) {
        let now = Utc::now();
        let mut runs = self.lock_runs();
        let Some(run) = runs.iter_mut().find(|run| run.id == run_id) else {
            return;
        };
        if let Some(task) = run.tasks.get_mut(index) {
            task.status = status;
            task.exit_code = exit_code;
            task.error = error;
            task.finished_at = Some(now);
            task.duration_ms = Some(duration_ms);
        }
        let all_done = run
            .tasks
            .iter()
            .all(|task| matches!(task.status, TaskStatus::Completed | TaskStatus::Failed));
        if all_done {
            run.status = if run.tasks.iter().any(|task| task.status == TaskStatus::Failed) {
                TaskRunStatus::Failed
            } else {
                TaskRunStatus::Completed
            };
            run.finished_at = Some(now);
        }
    }
}

fn wrapped_prompt(
    goal: &str,
    title: &str,
    domain: &str,
    prompt: &str,
    workspace: &Path,
    permission_mode: TaskPermissionMode,
) -> String {
    let mode = match permission_mode {
        TaskPermissionMode::ReadOnly => {
            "Read-only analysis. Do not modify files or run commands that change state."
        }
        TaskPermissionMode::WorkspaceWrite => {
            "You may modify files inside the current workspace only. Do not modify files outside it."
        }
    };
    format!(
        "You are one specialist agent in an AgentDock multi-agent run.\n\
         Overall goal: {goal}\n\
         Your task: {title}\n\
         Domain: {domain}\n\
         Workspace: {}\n\
         Permission mode: {mode}\n\n\
         Task instructions:\n{prompt}\n\n\
         Work independently on this task. When finished, return a concise summary of changes, evidence, and any remaining risks.",
        workspace.display()
    )
}

fn build_agent_command(
    runtime: &TaskAgentRuntime,
    workspace: &Path,
    prompt: &str,
    permission: TaskPermissionMode,
) -> Command {
    let mut command = Command::new(&runtime.program);
    match runtime.agent_id.as_str() {
        "codex" => {
            command.arg("exec");
            command.arg("--skip-git-repo-check");
            command.arg("--color").arg("never");
            command.arg("--sandbox").arg(match permission {
                TaskPermissionMode::ReadOnly => "read-only",
                TaskPermissionMode::WorkspaceWrite => "workspace-write",
            });
            command.arg("-C").arg(workspace);
            command.arg(prompt);
        }
        "claude-code" => {
            command.arg("-p");
            command.arg("--output-format").arg("text");
            command.arg("--permission-mode").arg(match permission {
                TaskPermissionMode::ReadOnly => "plan",
                TaskPermissionMode::WorkspaceWrite => "acceptEdits",
            });
            command.arg(prompt);
        }
        "cursor" => {
            command.arg("-p");
            command.arg("--output-format").arg("text");
            if permission == TaskPermissionMode::WorkspaceWrite {
                command.arg("--force");
            }
            command.arg(prompt);
        }
        _ => {
            command.arg(prompt);
        }
    }
    command
}
