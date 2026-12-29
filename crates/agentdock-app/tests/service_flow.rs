use std::collections::BTreeMap;

use agentdock_adapters::AdapterEnvironment;
use agentdock_app::AgentDock;
use agentdock_core::AgentDockError;
use agentdock_core::models::{AppSettings, DetectionStatus};
use agentdock_core::paths::AppPaths;

fn isolated() -> (tempfile::TempDir, AgentDock, AdapterEnvironment) {
    let tmp = tempfile::tempdir().expect("tempdir");
    let paths = AppPaths::from_home(tmp.path().join("app-home")).expect("paths");
    let home = tmp.path().join("home");
    std::fs::create_dir_all(&home).expect("home");
    let env = AdapterEnvironment::with_home(&home);
    let app = AgentDock::with_environment(paths, env.clone()).expect("app");
    (tmp, app, env)
}

#[test]
fn detection_uses_injected_home_and_does_not_require_cli() {
    let (tmp, app, _env) = isolated();
    let home = tmp.path().join("home");
    std::fs::create_dir_all(home.join(".codex")).expect("codex dir");
    std::fs::write(home.join(".codex").join("config.toml"), "model = \"test\"\n").expect("config");

    let agents = app.detect_agents(None).expect("detect");
    assert_eq!(agents.len(), 5);
    let codex = agents
        .iter()
        .find(|agent| agent.detection.agent_id == "codex")
        .expect("codex");
    assert_eq!(codex.detection.status, DetectionStatus::ConfigOnly);
    assert!(!codex.detection.installed);
    assert!(codex.detection.configured);
    assert!(
        codex
            .detection
            .evidence
            .iter()
            .any(|line| line.contains("config.toml"))
    );
    let injected_home = home.to_string_lossy();
    assert!(
        codex
            .detection
            .evidence
            .iter()
            .filter(|line| line.contains("config"))
            .all(|line| line.contains(injected_home.as_ref())),
        "config evidence must come from the injected home: {:?}",
        codex.detection.evidence
    );
}

#[test]
fn settings_persist_and_invalid_relative_paths_are_rejected() {
    let (tmp, app, env) = isolated();
    let workspace = tmp.path().join("workspace");
    std::fs::create_dir_all(&workspace).expect("workspace");
    let settings = AppSettings {
        theme: "light".into(),
        language: "en".into(),
        workspace: Some(workspace.to_string_lossy().to_string()),
        ..AppSettings::default()
    };
    let saved = app.update_settings(settings).expect("save");
    assert_eq!(saved.theme, "light");
    assert_eq!(saved.language, "en");

    let reopened = AgentDock::with_environment(app.paths().clone(), env.clone()).expect("reopen");
    let loaded = reopened.settings().expect("load");
    assert_eq!(loaded.theme, "light");
    assert_eq!(loaded.language, "en");
    assert_eq!(
        loaded.workspace.as_deref(),
        Some(
            workspace
                .canonicalize()
                .expect("canonical")
                .to_string_lossy()
                .as_ref()
        )
    );

    let mut invalid = loaded.clone();
    invalid.custom_agent_paths = BTreeMap::from([(
        "codex".to_string(),
        agentdock_core::models::CustomAgentPaths {
            config_path: Some("relative/path".into()),
            skills_path: None,
            cli_path: None,
        },
    )]);
    let result = reopened.update_settings(invalid);
    assert!(matches!(result, Err(AgentDockError::InvalidInput(_))));
}

#[test]
fn manual_config_backup_restores_a_modified_config_file() {
    let (tmp, app, _env) = isolated();
    let home = tmp.path().join("home");
    let config = home.join(".codex").join("config.toml");
    std::fs::create_dir_all(config.parent().expect("parent")).expect("dir");
    std::fs::write(&config, "model = \"original\"\n").expect("write");

    let backup = app.create_config_backup(None).expect("backup");
    assert!(backup.trigger == "manual_config_snapshot");
    assert_eq!(backup.file_count, 1);

    std::fs::write(&config, "model = \"changed outside AgentDock\"\n").expect("modify");
    let plan = app.plan_backup_restore(&backup.id).expect("restore plan");
    assert_eq!(plan.kind, agentdock_core::plan::PlanKind::BackupRestore);
    assert_eq!(plan.changes.len(), 1);
    app.execute_backup_restore(plan).expect("restore");
    assert_eq!(
        std::fs::read_to_string(&config).expect("read"),
        "model = \"original\"\n"
    );
    let backups = app.list_backups().expect("list");
    assert!(
        backups
            .iter()
            .any(|item| item.id == backup.id && item.restore_status == "restored")
    );
}

#[test]
fn scratch_workspace_test_does_not_touch_real_configuration() {
    // Guard against accidentally using non-temporary homes in this integration test suite.
    let (tmp, _app, env) = isolated();
    assert!(env.home_dir().starts_with(tmp.path()));
}
