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

fn request(tmp: &tempfile::TempDir, prompts: &[&str]) -> StartTaskRunRequest {
    let workspace = tmp.path().join("任务 workspace");
    std::fs::create_dir_all(&workspace).unwrap();
    StartTaskRunRequest {
        goal: "Verify lifecycle".into(),
        workspace: workspace.to_string_lossy().into_owned(),
        permission_mode: TaskPermissionMode::ReadOnly,
        tasks: prompts
            .iter()
            .enumerate()
            .map(|(n, prompt)| TaskDefinitionRequest {
                title: format!("Task {n}"),
                domain: "review".into(),
                agent_id: "claude-code".into(),
                prompt: (*prompt).into(),
            })
            .collect(),
    }
}

fn wait_until(mut condition: impl FnMut() -> bool) {
    let start = Instant::now();
    while !condition() {
        assert!(start.elapsed() < Duration::from_secs(5), "condition not reached");
        thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn cancelling_one_worker_stops_its_process_tree_and_keeps_its_peer() {
    let (tmp, app) = fixture_app();
    let run = app
        .start_task_run(request(&tmp, &["FIXTURE_TREE", "short"]))
        .unwrap();
    let workspace = std::path::Path::new(&run.workspace);
    wait_until(|| workspace.join("child.started").exists());
    assert!(app.cancel_task(&run.id, Some("not-a-task")).is_err());
    assert!(app.cancel_task("not-a-run", None).is_err());
    app.cancel_task(&run.id, Some(&run.tasks[0].id)).unwrap();
    app.cancel_task(&run.id, Some(&run.tasks[0].id)).unwrap();
    let result = wait_for_run(&app, &run.id);
    assert_eq!(result.status, TaskRunStatus::Cancelled);
    assert_eq!(result.tasks[0].status, TaskStatus::Cancelled);
    assert_eq!(result.tasks[0].exit_code, None);
    assert_eq!(result.tasks[1].status, TaskStatus::Completed);
    assert!(result.tasks[1].output.contains("fixture completed"));
    app.cancel_task(&run.id, None).unwrap();
    assert_eq!(app.task_run(&run.id).unwrap().revision, result.revision);
    thread::sleep(Duration::from_millis(1800));
    assert!(!workspace.join("child.escaped").exists());
}

#[test]
fn cancellation_is_scoped_and_history_omits_output_and_prompts() {
    let (tmp, app) = fixture_app();
    let run = app
        .start_task_run(request(&tmp, &["FIXTURE_SLEEP", "FIXTURE_SLEEP"]))
        .unwrap();
    let mut spec = request(&tmp, &["secret instructions"]);
    spec.goal = "token=hidden-goal".into();
    spec.tasks[0].title = "Authorization: hidden-header".into();
    let short = app.start_task_run(spec).unwrap();
    let done = wait_for_run(&app, &short.id);
    assert_eq!(done.status, TaskRunStatus::Completed);
    let summary = app.task_run_summaries();
    assert_eq!(summary[0].id, short.id);
    assert_eq!(summary[0].finished_count, 1);
    assert_eq!(summary[1].task_count, 2);
    let list = serde_json::to_string(&summary).unwrap();
    assert!(!list.contains("output") && !list.contains("prompt") && !list.contains("hidden-goal"));
    let detail = serde_json::to_string(&done).unwrap();
    assert!(!detail.contains("hidden-header") && !detail.contains("hidden-goal"));
    assert!(!detail.contains("\"prompt\":"));
    assert_eq!(app.clear_finished_tasks(), 1);
    assert!(app.task_run(&short.id).is_err());
    assert_eq!(app.task_run_summaries().len(), 1);
    app.cancel_task(&run.id, None).unwrap();
    let result = wait_for_run(&app, &run.id);
    assert!(result.tasks.iter().all(|t| t.status == TaskStatus::Cancelled));
    assert_eq!(app.clear_finished_tasks(), 1);
    assert!(app.task_run_summaries().is_empty());
}

#[test]
fn global_capacity_and_shutdown_do_not_admit_extra_jobs() {
    let (tmp, app) = fixture_app();
    let run = app.start_task_run(request(&tmp, &["FIXTURE_SLEEP"; 8])).unwrap();
    assert!(app.start_task_run(request(&tmp, &["blocked"])).is_err());
    assert_eq!(app.task_run_summaries().len(), 1);
    wait_until(|| {
        app.task_run(&run.id)
            .unwrap()
            .tasks
            .iter()
            .all(|t| t.output.contains("fixture waiting"))
    });
    app.shutdown_tasks();
    let result = app.task_run(&run.id).unwrap();
    assert_eq!(result.status, TaskRunStatus::Cancelled);
    assert!(result.tasks.iter().all(|t| t.status == TaskStatus::Cancelled));
    assert!(app.start_task_run(request(&tmp, &["blocked"])).is_err());
}

#[test]
fn deadline_distinguishes_timeouts_from_completed_peers_and_explicit_cancels() {
    let (tmp, app) = fixture_app();
    for seconds in [0, 86401] {
        assert!(
            app.start_task_run_with_timeout(request(&tmp, &["test"]), Some(seconds))
                .is_err()
        );
    }
    let run = app
        .start_task_run_with_timeout(request(&tmp, &["FIXTURE_SLEEP", "fast"]), Some(1))
        .unwrap();
    let result = wait_for_run(&app, &run.id);
    assert_eq!(result.status, TaskRunStatus::Failed);
    assert_eq!(result.tasks[0].status, TaskStatus::TimedOut);
    assert!(result.tasks[0].duration_ms.unwrap() >= 1000);
    assert_eq!(result.tasks[1].status, TaskStatus::Completed);
}

#[test]
fn output_is_bounded_and_credentials_never_reach_history() {
    let (tmp, app) = fixture_app();
    let run = app.start_task_run(request(&tmp, &["FIXTURE_OUTPUT"])).unwrap();
    let result = wait_for_run(&app, &run.id);
    let task = &result.tasks[0];
    assert_eq!(task.status, TaskStatus::Completed);
    assert!(task.output_truncated);
    assert_eq!(task.output.chars().count(), 120_000);
    assert!(task.output.contains("中文输出"));
    assert!(!task.output.contains("test-do-not-display"));
    assert!(serde_json::to_vec(&app.task_run_summaries()).unwrap().len() < 500);
}
