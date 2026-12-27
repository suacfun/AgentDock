use std::collections::BTreeMap;
use std::thread;
use std::time::{Duration, Instant};

use agentdock_adapters::AdapterEnvironment;
use agentdock_app::{
    AgentDock, StartTaskRunRequest, TaskDefinitionRequest, TaskPermissionMode, TaskRunState, TaskRunStatus,
    TaskStatus,
};
use agentdock_core::models::{AppSettings, CustomAgentPaths};
use agentdock_core::paths::AppPaths;

fn fixture_app() -> (tempfile::TempDir, AgentDock) {
    let tmp = tempfile::tempdir().expect("tempdir");
    let paths = AppPaths::from_home(tmp.path().join("app-home")).expect("paths");
    let env = AdapterEnvironment::with_home(tmp.path().join("home"));
    let app = AgentDock::with_environment(paths, env).expect("app");
    let settings = AppSettings {
        custom_agent_paths: BTreeMap::from([(
            "claude-code".to_string(),
            CustomAgentPaths {
                config_path: None,
                skills_path: None,
                cli_path: Some(env!("CARGO_BIN_EXE_task_fixture").to_string()),
            },
        )]),
        ..AppSettings::default()
    };
    app.update_settings(settings).expect("settings");
    (tmp, app)
}

fn wait_for_run(app: &AgentDock, run_id: &str) -> TaskRunState {
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        let run = app.task_run(run_id).expect("task run");
        if run.status != TaskRunStatus::Running {
            return run;
        }
        if Instant::now() >= deadline {
            panic!("task run did not finish in time: {:?}", run.tasks);
        }
        thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn tasks_run_concurrently_and_report_real_output() {
    let (tmp, app) = fixture_app();
    let workspace = tmp.path().join("workspace");
    let barrier = tmp.path().join("barrier");
    std::fs::create_dir_all(&workspace).expect("workspace");
    std::fs::create_dir_all(&barrier).expect("barrier");

    let agents = app.task_agents().expect("task agents");
    let claude = agents
        .iter()
        .find(|agent| agent.agent_id == "claude-code")
        .expect("claude agent");
    assert!(claude.available);
    assert!(
        claude
            .cli_path
            .as_deref()
            .unwrap_or_default()
            .contains("task_fixture")
    );

    let request = StartTaskRunRequest {
        goal: "Verify parallel task execution".into(),
        workspace: workspace.to_string_lossy().to_string(),
        permission_mode: TaskPermissionMode::ReadOnly,
        tasks: vec![
            TaskDefinitionRequest {
                title: "Task alpha".into(),
                domain: "research".into(),
                agent_id: "claude-code".into(),
                prompt: format!(
                    "Fixture barrier directory: {}\nMarker: task-alpha\nInspect alpha.",
                    barrier.display()
                ),
            },
            TaskDefinitionRequest {
                title: "Task beta".into(),
                domain: "review".into(),
                agent_id: "claude-code".into(),
                prompt: format!(
                    "Fixture barrier directory: {}\nMarker: task-beta\nInspect beta.",
                    barrier.display()
                ),
            },
        ],
    };
    let started = app.start_task_run(request).expect("start");
    assert_eq!(started.status, TaskRunStatus::Running);
    assert_eq!(started.tasks.len(), 2);

    let finished = wait_for_run(&app, &started.id);
    assert_eq!(
        finished.status,
        TaskRunStatus::Completed,
        "outputs: {:?}",
        finished.tasks
    );
    assert_eq!(finished.tasks.len(), 2);
    for task in &finished.tasks {
        assert_eq!(task.status, TaskStatus::Completed, "task: {}", task.title);
        assert_eq!(task.exit_code, Some(0));
        assert!(task.output.contains("fixture completed marker="));
        assert!(task.output.contains("--permission-mode"));
        assert!(task.output.contains("plan"));
        assert!(!task.output_truncated);
    }
    assert!(
        finished
            .tasks
            .iter()
            .any(|task| task.output.contains("task-alpha"))
    );
    assert!(
        finished
            .tasks
            .iter()
            .any(|task| task.output.contains("task-beta"))
    );
    assert!(app.task_runs().iter().any(|run| run.id == started.id));
}

#[test]
fn tasks_report_a_non_zero_cli_exit() {
    let (tmp, app) = fixture_app();
    let workspace = tmp.path().join("workspace");
    std::fs::create_dir_all(&workspace).expect("workspace");
    let request = StartTaskRunRequest {
        goal: "Verify failure reporting".into(),
        workspace: workspace.to_string_lossy().to_string(),
        permission_mode: TaskPermissionMode::WorkspaceWrite,
        tasks: vec![TaskDefinitionRequest {
            title: "Failing task".into(),
            domain: "coding".into(),
            agent_id: "claude-code".into(),
            prompt: "FIXTURE_FAIL".into(),
        }],
    };
    let started = app.start_task_run(request).expect("start");
    let finished = wait_for_run(&app, &started.id);
    assert_eq!(finished.status, TaskRunStatus::Failed);
    let task = &finished.tasks[0];
    assert_eq!(task.status, TaskStatus::Failed);
    assert_eq!(task.exit_code, Some(2));
    assert!(task.error.as_deref().unwrap_or_default().contains("2"));
}
