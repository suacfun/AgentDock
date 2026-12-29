use std::collections::BTreeMap;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use crate::task_output::read_output;
use agentdock_adapters::cli::spawn_cli;
use agentdock_core::redaction::display_text;

use agentdock_core::{AgentDockError, Result};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

const MAX_TASKS: usize = 8;
const MAX_OUTPUT_CHARS: usize = 120_000;
const MAX_RUNS: usize = 30;
const POLL: Duration = Duration::from_millis(40);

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
    Cancelling,
    Cancelled,
    TimedOut,
    Completed,
    Failed,
}

impl TaskStatus {
    fn active(self) -> bool {
        matches!(self, Self::Pending | Self::Running | Self::Cancelling)
    }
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
    pub status: TaskStatus,
    pub output: String,
    pub output_truncated: bool,
    #[serde(skip)]
    output_chars: usize,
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
    Cancelled,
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
    pub revision: u64,
    pub timeout_secs: Option<u64>,
    pub created_at: DateTime<Utc>,
    pub finished_at: Option<DateTime<Utc>>,
    pub tasks: Vec<TaskItemState>,
}

/// Lightweight history for the UI. Fetch output only for the selected revision.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskRunSummary {
    pub id: String,
    pub goal: String,
    pub status: TaskRunStatus,
    pub revision: u64,
    pub task_count: usize,
    pub finished_count: usize,
    pub created_at: DateTime<Utc>,
    pub finished_at: Option<DateTime<Utc>>,
}

struct TaskExecution {
    timeout: Option<Duration>,
    index: usize,
    runtime: TaskAgentRuntime,
    workspace: PathBuf,
    wrapped_prompt: String,
    permission: TaskPermissionMode,
}

#[derive(Default)]
struct History {
    runs: Vec<TaskRunState>,
    closing: bool,
}

#[derive(Clone, Default)]
pub struct TaskService {
    history: Arc<Mutex<History>>,
}

impl TaskService {
    pub fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, History> {
        self.history
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn list_runs(&self) -> Vec<TaskRunState> {
        let mut runs = self.lock().runs.clone();
        runs.sort_by_key(|run| std::cmp::Reverse(run.created_at));
        runs
    }

    pub fn get_run(&self, run_id: &str) -> Result<TaskRunState> {
        self.lock()
            .runs
            .iter()
            .find(|run| run.id == run_id)
            .cloned()
            .ok_or_else(|| AgentDockError::NotFound(format!("task run '{run_id}' was not found")))
    }

    pub fn summaries(&self) -> Vec<TaskRunSummary> {
        self.lock()
            .runs
            .iter()
            .rev()
            .map(|run| TaskRunSummary {
                id: run.id.clone(),
                goal: run.goal.clone(),
                status: run.status,
                revision: run.revision,
                task_count: run.tasks.len(),
                finished_count: run.tasks.iter().filter(|task| !task.status.active()).count(),
                created_at: run.created_at,
                finished_at: run.finished_at,
            })
            .collect()
    }

    pub fn clear_finished(&self) -> usize {
        let mut history = self.lock();
        let before = history.runs.len();
        history.runs.retain(|run| run.status == TaskRunStatus::Running);
        before - history.runs.len()
    }

    /// Mark only non-terminal tasks. Workers own their process handles. No
    /// caller can kill an arbitrary PID or rewrite the outcome of an old task.
    pub fn cancel(&self, run_id: &str, task_id: Option<&str>) -> Result<()> {
        let mut history = self.lock();
        let run = history
            .runs
            .iter_mut()
            .find(|run| run.id == run_id)
            .ok_or_else(|| AgentDockError::NotFound("task run was not found".into()))?;
        if let Some(id) = task_id
            && !run.tasks.iter().any(|task| task.id == id)
        {
            return Err(AgentDockError::NotFound(
                "task does not belong to this run".into(),
            ));
        }
        Self::mark_cancelling(run, task_id);
        Ok(())
    }

    fn mark_cancelling(run: &mut TaskRunState, task_id: Option<&str>) {
        for task in &mut run.tasks {
            if task_id.is_none_or(|id| task.id == id)
                && matches!(task.status, TaskStatus::Pending | TaskStatus::Running)
            {
                task.status = TaskStatus::Cancelling;
                run.revision += 1;
            }
        }
    }

    pub fn shutdown(&self) {
        {
            let mut history = self.lock();
            history.closing = true;
            for run in &mut history.runs {
                Self::mark_cancelling(run, None);
            }
        }
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(3)
            && self
                .lock()
                .runs
                .iter()
                .any(|r| r.status == TaskRunStatus::Running)
        {
            thread::sleep(POLL);
        }
    }

    pub(crate) fn start_run(
        &self,
        request: StartTaskRunRequest,
        runtimes: &BTreeMap<String, TaskAgentRuntime>,
        timeout_secs: Option<u64>,
    ) -> Result<TaskRunState> {
        if timeout_secs.is_some_and(|s| !(1..=86_400).contains(&s)) {
            return Err(AgentDockError::InvalidInput(
                "task time limit must be 1 to 86400 seconds".into(),
            ));
        }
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
        if !workspace.is_absolute() || !workspace.is_dir() {
            return Err(AgentDockError::InvalidInput(
                "select an existing workspace directory using its absolute path".into(),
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
                    "task {} has no domain",
                    index + 1
                )));
            }
            if prompt.is_empty() {
                return Err(AgentDockError::InvalidInput(format!(
                    "task {} has no prompt",
                    index + 1
                )));
            }
            let runtime = runtimes.get(&task.agent_id).cloned().ok_or_else(|| {
                AgentDockError::InvalidInput(format!(
                    "the selected agent for task {} has no runnable CLI",
                    index + 1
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
            if title.chars().count() > 200
                || domain.len() > 80
                || goal.chars().count() > 2000
                || wrapped_prompt.encode_utf16().count() > 24_000
                || wrapped_prompt.contains('\0')
            {
                return Err(AgentDockError::InvalidInput(format!(
                    "task {} contains invalid or excessively long text",
                    index + 1
                )));
            }
            states.push(TaskItemState {
                id: format!("task-{}", Uuid::new_v4().simple()),
                title: display_text(&title).into_owned(),
                domain: display_text(&domain).into_owned(),
                agent_id: runtime.agent_id.clone(),
                agent_name: runtime.display_name.clone(),
                status: TaskStatus::Pending,
                output_chars: 0,
                output: String::new(),
                output_truncated: false,
                error: None,
                exit_code: None,
                started_at: None,
                finished_at: None,
                duration_ms: None,
            });
            executions.push(TaskExecution {
                timeout: timeout_secs.map(Duration::from_secs),
                index,
                runtime,
                workspace: workspace.clone(),
                wrapped_prompt,
                permission: request.permission_mode,
            });
        }

        let state = TaskRunState {
            id: run_id.clone(),
            goal: display_text(&goal).into_owned(),
            timeout_secs,
            revision: 0,
            workspace: workspace.to_string_lossy().to_string(),
            permission_mode: request.permission_mode,
            status: TaskRunStatus::Running,
            created_at: now,
            finished_at: None,
            tasks: states,
        };
        {
            let mut history = self.lock();
            if history.closing {
                return Err(AgentDockError::InvalidInput(
                    "task service is shutting down".into(),
                ));
            }
            let active = history
                .runs
                .iter()
                .flat_map(|run| &run.tasks)
                .filter(|task| task.status.active())
                .count();
            if active + executions.len() > MAX_TASKS {
                return Err(AgentDockError::InvalidInput(format!(
                    "at most {MAX_TASKS} active tasks across all runs; wait for a task to finish"
                )));
            }
            if history.runs.len() >= MAX_RUNS
                && let Some(index) = history
                    .runs
                    .iter()
                    .position(|r| r.status != TaskRunStatus::Running)
            {
                history.runs.remove(index);
            }
            history.runs.push(state.clone());
        }
        for execution in executions {
            let service = self.clone();
            let id = run_id.clone();
            let index = execution.index;
            if let Err(error) = thread::Builder::new().spawn(move || service.execute_task(&id, execution)) {
                self.finish_task(
                    &run_id,
                    index,
                    Err(format!("failed to start task worker: {error}")),
                    0,
                );
            }
        }
        Ok(state)
    }

    fn execute_task(&self, run_id: &str, execution: TaskExecution) {
        let index = execution.index;
        let started = Instant::now();
        let result = self.supervise(run_id, execution, started);
        self.finish_task(run_id, index, result, started.elapsed().as_millis() as u64);
    }

    fn supervise(
        &self,
        run_id: &str,
        execution: TaskExecution,
        started: Instant,
    ) -> std::result::Result<TaskEnd, String> {
        let index = execution.index;
        {
            let mut history = self.lock();
            let run = history
                .runs
                .iter_mut()
                .find(|run| run.id == run_id)
                .ok_or_else(|| "active run unavailable".to_string())?;
            let task = &mut run.tasks[index];
            if task.status == TaskStatus::Cancelling {
                return Ok(TaskEnd::Cancelled);
            }
            task.status = TaskStatus::Running;
            task.started_at = Some(Utc::now());
            run.revision += 1;
        }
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
        let mut child = spawn_cli(command).map_err(|e| format!("failed to start CLI: {e}"))?;
        let stdout = child.stdout().take().ok_or("CLI stdout unavailable")?;
        let stderr = child.stderr().take().ok_or("CLI stderr unavailable")?;
        let readers = [
            self.start_reader(run_id.to_owned(), index, stdout)?,
            self.start_reader(run_id.to_owned(), index, stderr)?,
        ];

        let outcome = loop {
            if let Some(exit) = child
                .try_wait()
                .map_err(|e| format!("wait for CLI failed: {e}"))?
            {
                break TaskEnd::Exited(exit);
            }
            let cancelled = self
                .lock()
                .runs
                .iter()
                .find(|run| run.id == run_id)
                .is_none_or(|run| run.tasks[index].status == TaskStatus::Cancelling);
            if cancelled || execution.timeout.is_some_and(|limit| started.elapsed() >= limit) {
                if let Err(e) = child.kill() {
                    // The CLI may have exited between the poll and the stop request.
                    if let Ok(Some(exit)) = child.try_wait() {
                        break TaskEnd::Exited(exit);
                    }
                    return Err(format!("could not stop the CLI process tree: {e}"));
                }
                break if cancelled {
                    TaskEnd::Cancelled
                } else {
                    TaskEnd::TimedOut
                };
            }
            thread::sleep(POLL);
        };
        // Release the process tree before joining readers. On Unix a child of
        // an exited group leader can still hold the inherited pipes.
        drop(child);
        let drain = Instant::now();
        for reader in readers {
            while !reader.is_finished() {
                if drain.elapsed() > Duration::from_secs(2) {
                    return Err("CLI output remained open after exit".to_string());
                }
                thread::sleep(Duration::from_millis(5));
            }
            reader
                .join()
                .map_err(|_| "output worker stopped unexpectedly")?
                .map_err(|e| format!("failed to read CLI output: {e}"))?;
        }
        Ok(outcome)
    }

    fn start_reader(
        &self,
        run_id: String,
        index: usize,
        stream: impl Read + Send + 'static,
    ) -> std::result::Result<thread::JoinHandle<io::Result<()>>, String> {
        let service = self.clone();
        thread::Builder::new()
            .spawn(move || {
                read_output(stream, |text, omitted| {
                    service.append_output(&run_id, index, text, omitted)
                })
            })
            .map_err(|e| format!("failed to start CLI output reader: {e}"))
    }

    fn append_output(&self, run_id: &str, index: usize, text: &str, omitted: bool) -> bool {
        let mut history = self.lock();
        let Some(run) = history.runs.iter_mut().find(|run| run.id == run_id) else {
            return false;
        };
        let task = &mut run.tasks[index];
        if !task.status.active() {
            return false;
        }
        let remaining = MAX_OUTPUT_CHARS.saturating_sub(task.output_chars);
        let chars = text.chars().count();
        if chars > remaining {
            task.output.extend(text.chars().take(remaining));
        } else {
            task.output.push_str(text);
        }
        task.output_chars += chars.min(remaining);
        task.output_truncated |= omitted || chars > remaining;
        run.revision += 1;
        chars <= remaining
    }

    fn finish_task(
        &self,
        run_id: &str,
        index: usize,
        outcome: std::result::Result<TaskEnd, String>,
        duration_ms: u64,
    ) {
        let now = Utc::now();
        let mut history = self.lock();
        let Some(run) = history.runs.iter_mut().find(|run| run.id == run_id) else {
            return;
        };
        let task = &mut run.tasks[index];
        match outcome {
            Ok(TaskEnd::Exited(exit)) => {
                task.exit_code = exit.code();
                if exit.success() {
                    task.status = TaskStatus::Completed;
                } else {
                    task.status = TaskStatus::Failed;
                    task.error = Some(exit.code().map_or_else(
                        || format!("CLI stopped: {exit}"),
                        |code| format!("CLI exited with code {code}"),
                    ));
                }
            }
            Ok(TaskEnd::Cancelled) => task.status = TaskStatus::Cancelled,
            Ok(TaskEnd::TimedOut) => task.status = TaskStatus::TimedOut,
            Err(error) => {
                task.status = TaskStatus::Failed;
                task.error = Some(error);
            }
        }
        task.finished_at = Some(now);
        task.duration_ms = Some(duration_ms);
        run.revision += 1;
        if run.tasks.iter().all(|task| !task.status.active()) {
            run.status = if run
                .tasks
                .iter()
                .any(|task| matches!(task.status, TaskStatus::Failed | TaskStatus::TimedOut))
            {
                TaskRunStatus::Failed
            } else if run.tasks.iter().any(|task| task.status == TaskStatus::Cancelled) {
                TaskRunStatus::Cancelled
            } else {
                TaskRunStatus::Completed
            };
            run.finished_at = Some(now);
        }
    }
}

enum TaskEnd {
    Cancelled,
    TimedOut,
    Exited(std::process::ExitStatus),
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
        "gemini-cli" => {
            command.arg("--output-format").arg("text");
            command.arg("--approval-mode").arg(match permission {
                TaskPermissionMode::ReadOnly => "plan",
                TaskPermissionMode::WorkspaceWrite => "auto_edit",
            });
            command.arg("--skip-trust");
            command.arg("-p").arg(prompt);
        }
        "opencode" => {
            command.arg("run");
            command.arg("--agent").arg(match permission {
                TaskPermissionMode::ReadOnly => "plan",
                TaskPermissionMode::WorkspaceWrite => "build",
            });
            command.arg(prompt);
        }
        _ => {
            command.arg(prompt);
        }
    }
    command
}

#[cfg(test)]
mod tests {
    use super::*;

    fn runtime(agent_id: &str, program: &str) -> TaskAgentRuntime {
        TaskAgentRuntime {
            agent_id: agent_id.into(),
            display_name: agent_id.into(),
            program: PathBuf::from(program),
        }
    }

    fn args(agent_id: &str, program: &str, permission: TaskPermissionMode) -> Vec<String> {
        let command = build_agent_command(
            &runtime(agent_id, program),
            Path::new("workspace"),
            "do the task",
            permission,
        );
        command
            .get_args()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn gemini_commands_select_plan_and_auto_edit_modes() {
        let read_only = args("gemini-cli", "gemini", TaskPermissionMode::ReadOnly);
        assert_eq!(
            read_only,
            vec![
                "--output-format",
                "text",
                "--approval-mode",
                "plan",
                "--skip-trust",
                "-p",
                "do the task"
            ]
        );
        let write = args("gemini-cli", "gemini", TaskPermissionMode::WorkspaceWrite);
        assert!(
            write
                .windows(2)
                .any(|pair| pair[0] == "--approval-mode" && pair[1] == "auto_edit")
        );
    }

    #[test]
    fn opencode_commands_select_plan_and_build_agents() {
        let read_only = args("opencode", "opencode", TaskPermissionMode::ReadOnly);
        assert_eq!(read_only, vec!["run", "--agent", "plan", "do the task"]);
        let write = args("opencode", "opencode", TaskPermissionMode::WorkspaceWrite);
        assert_eq!(write, vec!["run", "--agent", "build", "do the task"]);
    }
}
