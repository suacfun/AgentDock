mod commands;

use agentdock_app::AgentDock;
use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let result = tauri::Builder::default()
        .setup(|app| {
            let service = AgentDock::open_default()?;
            app.manage(service);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::app_info,
            commands::pick_path,
            commands::settings_get,
            commands::settings_update,
            commands::dashboard_get,
            commands::agents_detect,
            commands::agents_validate,
            commands::config_locations,
            commands::skills_list,
            commands::skills_check_copies,
            commands::skills_inspect_source,
            commands::skills_plan_install,
            commands::skills_plan_distribute,
            commands::skills_execute_install,
            commands::open_external_url,
            commands::skills_plan_remove,
            commands::skills_execute_remove,
            commands::skills_scan,
            commands::skills_scan_all,
            commands::skills_files,
            commands::skills_read_file,
            commands::mcp_list,
            commands::mcp_preview_import,
            commands::mcp_plan_import,
            commands::mcp_plan_remove,
            commands::mcp_execute_plan,
            commands::mcp_test,
            commands::mcp_latest_test,
            commands::security_findings,
            commands::security_summary,
            commands::operations_list,
            commands::diagnostics_run,
            commands::backups_list,
            commands::backups_create,
            commands::backups_plan_restore,
            commands::backups_execute_restore,
            commands::backups_delete,
            commands::plans_discard,
            commands::github_search,
            commands::task_agents,
            commands::task_start,
            commands::task_run,
            commands::task_runs,
            commands::task_cancel,
            commands::task_clear_finished,
            commands::manager_providers,
            commands::manager_plan,
        ])
        .build(tauri::generate_context!());
    match result {
        Ok(app) => app.run(|handle, event| {
            if matches!(event, tauri::RunEvent::Exit)
                && let Some(service) = handle.try_state::<AgentDock>()
            {
                service.shutdown_tasks();
            }
        }),
        Err(error) => {
            eprintln!("AgentDock failed to start: {error}");
            std::process::exit(1);
        }
    }
}
