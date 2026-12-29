use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};

use agentdock_app::AgentDock;
use agentdock_core::models::{McpServerView, Scope, SkillSummary};
use agentdock_core::plan::{ExecutionResult, OperationPlan};
use agentdock_core::{AgentDockError, Result};
use agentdock_mcp::{McpImportPlanRequest, McpTestRequest};
use agentdock_security::scan_directory;
use agentdock_skills::{
    SkillDistributionRequest, SkillInstallPlanRequest, SkillRemovePlanRequest, SkillScanRequest,
    SkillSourceInput,
};
use clap::{Parser, Subcommand, ValueEnum};
use serde::Serialize;

#[derive(Parser)]
#[command(
    name = "agentdock",
    version,
    about = "Local-first manager for AI Agent Skills, MCP servers, and configurations."
)]
struct Cli {
    /// Print machine-readable JSON.
    #[arg(long, global = true)]
    json: bool,
    /// Print additional details (data directory, resolved workspace).
    #[arg(long, short, global = true)]
    verbose: bool,
    /// Build and print plans; do not write files or execute installs.
    #[arg(long, global = true)]
    dry_run: bool,
    #[command(subcommand)]
    command: Commands,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum CliScope {
    Global,
    Project,
}

impl From<CliScope> for Scope {
    fn from(value: CliScope) -> Self {
        match value {
            CliScope::Global => Scope::Global,
            CliScope::Project => Scope::Project,
        }
    }
}

#[derive(Subcommand)]
enum Commands {
    /// Detect and inspect supported agents.
    Agents {
        #[command(subcommand)]
        command: AgentsCommand,
    },
    /// Inspect, install, distribute, remove, and scan Skills.
    Skills {
        #[command(subcommand)]
        command: SkillsCommand,
    },
    /// Inspect, import, remove, and test MCP servers.
    Mcp {
        #[command(subcommand)]
        command: McpCommand,
    },
    /// Diagnose installed developer tools without installing anything.
    Doctor,
    /// List, create, restore, and delete configuration backups.
    Backup {
        #[command(subcommand)]
        command: BackupCommand,
    },
}

#[derive(Subcommand)]
enum AgentsCommand {
    List {
        #[arg(long)]
        workspace: Option<PathBuf>,
    },
    Detect {
        #[arg(long)]
        workspace: Option<PathBuf>,
    },
}

#[derive(Subcommand)]
enum SkillsCommand {
    List {
        #[arg(long)]
        workspace: Option<PathBuf>,
    },
    Search {
        query: String,
        #[arg(long)]
        workspace: Option<PathBuf>,
    },
    /// Search public GitHub repositories by keyword.
    GithubSearch {
        query: String,
        #[arg(long, default_value = "best")]
        sort: String,
        #[arg(long, default_value_t = 1)]
        page: u32,
    },
    Inspect {
        /// Local directory, ZIP file, or GitHub URL.
        source: String,
    },
    Install {
        /// Local directory, ZIP file, or GitHub URL.
        source: String,
        #[arg(long = "agent", value_delimiter = ',', required = true)]
        agent: Vec<String>,
        #[arg(long, value_enum, default_value_t = CliScope::Global)]
        scope: CliScope,
        #[arg(long)]
        workspace: Option<PathBuf>,
        /// Select a skill by name or candidate id (required when the source has multiple).
        #[arg(long = "skill", value_delimiter = ',')]
        skill: Vec<String>,
        #[arg(long)]
        yes: bool,
        #[arg(long)]
        overwrite: bool,
    },
    Remove {
        name: String,
        /// Target agent(s); omitted means all active managed installations.
        #[arg(long = "agent", value_delimiter = ',')]
        agent: Vec<String>,
        #[arg(long)]
        workspace: Option<PathBuf>,
        #[arg(long)]
        yes: bool,
    },
    /// Distribute an already-imported library skill to more agents.
    Distribute {
        name: String,
        #[arg(long = "agent", value_delimiter = ',', required = true)]
        agent: Vec<String>,
        #[arg(long)]
        content_hash: Option<String>,
        #[arg(long, value_enum, default_value_t = CliScope::Global)]
        scope: CliScope,
        #[arg(long)]
        workspace: Option<PathBuf>,
        #[arg(long)]
        overwrite: bool,
        #[arg(long)]
        yes: bool,
    },
    /// Compare managed Skills with installation receipts and optional local source.
    Check {
        /// A single folder containing SKILL.md. No URLs are fetched.
        #[arg(long)]
        source: Option<PathBuf>,
        #[arg(long)]
        workspace: Option<PathBuf>,
    },
    /// Applying upstream updates is not implemented. Use "skills check" to compare.
    Update {
        name: String,
        #[arg(long)]
        yes: bool,
    },
    Scan {
        path: PathBuf,
        #[arg(long)]
        workspace: Option<PathBuf>,
    },
}

#[derive(Subcommand)]
enum McpCommand {
    List {
        #[arg(long)]
        workspace: Option<PathBuf>,
    },
    Import {
        file: PathBuf,
        #[arg(long = "agent", value_delimiter = ',', required = true)]
        agent: Vec<String>,
        #[arg(long, value_enum, default_value_t = CliScope::Global)]
        scope: CliScope,
        #[arg(long)]
        workspace: Option<PathBuf>,
        #[arg(long)]
        yes: bool,
    },
    Test {
        name: String,
        #[arg(long)]
        agent: String,
        #[arg(long, value_enum, default_value_t = CliScope::Global)]
        scope: CliScope,
        #[arg(long)]
        workspace: Option<PathBuf>,
    },
    Inspect {
        name: String,
    },
}

#[derive(Subcommand)]
enum BackupCommand {
    List,
    Create {
        #[arg(long)]
        workspace: Option<PathBuf>,
    },
    Restore {
        id: String,
        #[arg(long)]
        yes: bool,
    },
    Delete {
        id: String,
        #[arg(long)]
        yes: bool,
    },
}

#[derive(Serialize)]
struct ErrorOutput<'a> {
    ok: bool,
    error: ErrorBody<'a>,
}

#[derive(Serialize)]
struct ErrorBody<'a> {
    code: &'a str,
    message: String,
}

fn main() {
    let cli = Cli::parse();
    let json = cli.json;
    if let Err(error) = run(cli) {
        if matches!(error, AgentDockError::Reported(_)) {
            std::process::exit(1);
        }
        if json {
            let payload = ErrorOutput {
                ok: false,
                error: ErrorBody {
                    code: error.code(),
                    message: error.to_string(),
                },
            };
            if let Ok(text) = serde_json::to_string_pretty(&payload) {
                println!("{text}");
            }
        } else {
            eprintln!("error[{}]: {error}", error.code());
        }
        std::process::exit(1);
    }
}

fn run(cli: Cli) -> Result<()> {
    let app = AgentDock::open_default()?;
    if cli.verbose && !cli.json {
        eprintln!("AgentDock data directory: {}", app.paths().home.display());
    }
    let json = cli.json;
    let dry_run = cli.dry_run;
    match cli.command {
        Commands::Agents { command } => match command {
            AgentsCommand::List { workspace } => {
                let workspace = workspace_for(&app, workspace.as_deref())?;
                let agents = app.detect_agents(workspace.as_deref())?;
                if json {
                    print_json(&agents)?;
                } else {
                    println!("{:<14} {:<16} {:<10} CONFIG", "AGENT", "STATUS", "VERSION");
                    for agent in &agents {
                        println!(
                            "{:<14} {:<16} {:<10} {}",
                            agent.detection.agent_id,
                            serde_json::to_string(&agent.detection.status)
                                .unwrap_or_default()
                                .trim_matches('"'),
                            agent.detection.cli_version.as_deref().unwrap_or("-"),
                            agent
                                .detection
                                .config_dir
                                .as_ref()
                                .map(|p| p.display().to_string())
                                .unwrap_or_else(|| "-".into())
                        );
                    }
                }
            }
            AgentsCommand::Detect { workspace } => {
                let workspace = workspace_for(&app, workspace.as_deref())?;
                let agents = app.detect_agents(workspace.as_deref())?;
                if json {
                    print_json(&agents)?;
                } else {
                    for agent in &agents {
                        println!("{} ({})", agent.detection.display_name, agent.detection.agent_id);
                        println!("  status: {:?}", agent.detection.status);
                        println!(
                            "  installed: {}  configured: {}",
                            agent.detection.installed, agent.detection.configured
                        );
                        if let Some(message) = &agent.detection.message {
                            println!("  message: {message}");
                        }
                        for evidence in &agent.detection.evidence {
                            println!("  - {evidence}");
                        }
                    }
                }
            }
        },
        Commands::Skills { command } => match command {
            SkillsCommand::List { workspace } => {
                let workspace = workspace_for(&app, workspace.as_deref())?;
                let summaries = app.list_skill_summaries(workspace.as_deref())?;
                print_skills(&summaries, json)?;
            }
            SkillsCommand::Search { query, workspace } => {
                let workspace = workspace_for(&app, workspace.as_deref())?;
                let summaries = app.list_skill_summaries(workspace.as_deref())?;
                let query = query.to_ascii_lowercase();
                let filtered: Vec<SkillSummary> = summaries
                    .into_iter()
                    .filter(|skill| {
                        skill.name.to_ascii_lowercase().contains(&query)
                            || skill.description.to_ascii_lowercase().contains(&query)
                    })
                    .collect();
                print_skills(&filtered, json)?;
            }
            SkillsCommand::GithubSearch { query, sort, page } => {
                let result = app.search_github_repositories(&query, &sort, page)?;
                if json {
                    print_json(&result)?;
                } else {
                    println!(
                        "GitHub repositories for '{}': {} result(s), page {}",
                        result.query, result.total_count, result.page
                    );
                    for repo in &result.items {
                        println!(
                            "{:<44} ★{:>7} {:<12} {}",
                            repo.full_name,
                            repo.stars,
                            repo.language.as_deref().unwrap_or("-"),
                            repo.description.as_deref().unwrap_or("")
                        );
                    }
                }
            }
            SkillsCommand::Inspect { source } => {
                let inspection = app.skills().inspect_source(source_from_text(&source))?;
                if json {
                    print_json(&inspection)?;
                } else {
                    println!(
                        "Source: {} ({})",
                        inspection.source_display, inspection.source_kind
                    );
                    if let Some(sha) = &inspection.commit_sha {
                        println!("Commit: {sha}");
                    }
                    for warning in &inspection.warnings {
                        println!("warning: {warning}");
                    }
                    for candidate in &inspection.candidates {
                        println!(
                            "- {} [{}] valid={} version={} files={} size={}B hash={}",
                            candidate.name,
                            candidate.id,
                            candidate.valid,
                            candidate.version_label.as_deref().unwrap_or("Unknown"),
                            candidate.file_count,
                            candidate.size_bytes,
                            candidate.content_hash.as_deref().unwrap_or("-")
                        );
                        for warning in &candidate.warnings {
                            println!("    warning: {warning}");
                        }
                    }
                }
            }
            SkillsCommand::Install {
                source,
                agent,
                scope,
                workspace,
                skill,
                yes,
                overwrite,
            } => {
                let workspace = workspace_for(&app, workspace.as_deref())?;
                let registry = app.registry()?;
                let inspection = app.skills().inspect_source(source_from_text(&source))?;
                if inspection.candidates.is_empty() {
                    return Err(AgentDockError::NotFound(
                        "the source contains no installable SKILL.md candidates".into(),
                    ));
                }
                let mut selected_ids = Vec::new();
                if skill.is_empty() {
                    if inspection.candidates.len() == 1 {
                        selected_ids.push(inspection.candidates[0].id.clone());
                    } else {
                        let names = inspection
                            .candidates
                            .iter()
                            .map(|candidate| format!("{} ({})", candidate.name, candidate.id))
                            .collect::<Vec<_>>()
                            .join(", ");
                        return Err(AgentDockError::InvalidInput(format!(
                            "the source contains multiple skills; pass --skill <name>. Candidates: {names}"
                        )));
                    }
                } else {
                    for requested in &skill {
                        let candidate = inspection
                            .candidates
                            .iter()
                            .find(|candidate| candidate.name == *requested || candidate.id == *requested)
                            .ok_or_else(|| {
                                AgentDockError::NotFound(format!(
                                    "skill '{requested}' was not found in the source"
                                ))
                            })?;
                        selected_ids.push(candidate.id.clone());
                    }
                }
                let plans = app.skills().plan_install(
                    &registry,
                    SkillInstallPlanRequest {
                        inspection_id: inspection.inspection_id,
                        candidate_ids: selected_ids,
                        agent_ids: agent.clone(),
                        scope: scope.into(),
                        workspace: workspace.clone(),
                        overwrite,
                    },
                )?;
                if dry_run || !json {
                    print_plans(&plans, json)?;
                }
                if dry_run {
                    return Ok(());
                }
                confirm("Install the planned skill files and create backups?", yes, json)?;
                if json {
                    let mut results = Vec::new();
                    for plan in plans {
                        results.push(app.skills().execute_install_plan(plan)?);
                    }
                    print_json(&results)?;
                } else {
                    for plan in plans {
                        print_execution(&app.skills().execute_install_plan(plan)?);
                    }
                }
            }
            SkillsCommand::Remove {
                name,
                agent,
                workspace: _,
                yes,
            } => {
                let registry = app.registry()?;
                let plan = app.skills().plan_remove(
                    &registry,
                    SkillRemovePlanRequest {
                        skill_name: name,
                        content_hash: None,
                        agent_ids: if agent.is_empty() { None } else { Some(agent) },
                    },
                )?;
                if dry_run || !json {
                    print_plane(&plan, json)?;
                }
                if dry_run {
                    return Ok(());
                }
                confirm(
                    "Remove the managed skill copies? A backup will be created.",
                    yes,
                    json,
                )?;
                let result = app.skills().execute_remove_plan(plan)?;
                if json {
                    print_json(&result)?;
                } else {
                    print_execution(&result);
                }
            }
            SkillsCommand::Distribute {
                name,
                agent,
                content_hash,
                scope,
                workspace,
                overwrite,
                yes,
            } => {
                let workspace = workspace_for(&app, workspace.as_deref())?;
                let registry = app.registry()?;
                let summaries = app.list_skill_summaries(workspace.as_deref())?;
                let matching: Vec<_> = summaries
                    .into_iter()
                    .filter(|summary| summary.name == name)
                    .filter(|summary| {
                        content_hash
                            .as_deref()
                            .map(|hash| summary.content_hash.as_deref() == Some(hash))
                            .unwrap_or(true)
                    })
                    .collect();
                if matching.is_empty() {
                    return Err(AgentDockError::NotFound(format!(
                        "no skill named '{name}' was found in AgentDock's library/managed installations; import it first"
                    )));
                }
                if matching.len() > 1 {
                    return Err(AgentDockError::InvalidInput(
                        "multiple versions of this skill exist; pass --content-hash to choose one".into(),
                    ));
                }
                let summary = matching
                    .into_iter()
                    .next()
                    .ok_or_else(|| AgentDockError::Internal("matching skill disappeared".into()))?;
                let hash = summary.content_hash.ok_or_else(|| {
                    AgentDockError::InvalidInput(
                        "this skill has no content hash; import it before distributing".into(),
                    )
                })?;
                let plan = app.skills().plan_distribute(
                    &registry,
                    SkillDistributionRequest {
                        skill_name: summary.name.clone(),
                        content_hash: hash,
                        agent_ids: agent,
                        scope: scope.into(),
                        workspace: workspace.clone(),
                        overwrite,
                    },
                )?;
                if dry_run || !json {
                    print_plane(&plan, json)?;
                }
                if dry_run {
                    return Ok(());
                }
                confirm(
                    "Distribute this skill library copy to the selected agents?",
                    yes,
                    json,
                )?;
                let result = app.skills().execute_install_plan(plan)?;
                if json {
                    print_json(&result)?;
                } else {
                    print_execution(&result);
                }
            }
            SkillsCommand::Check { workspace, source } => {
                let workspace = workspace_for(&app, workspace.as_deref())?;
                let source = source
                    .as_deref()
                    .map(|path| {
                        std::path::absolute(path)
                            .map_err(|e| AgentDockError::io_path("resolve source", path, e))
                    })
                    .transpose()?;
                let report = app.check_skill_copies(workspace.as_deref(), source.as_deref())?;
                if json {
                    print_json(&report)?;
                } else {
                    println!(
                        "Checked {} managed copies at {}",
                        report.copies.len(),
                        report.checked_at
                    );
                    if let Some(candidate) = &report.candidate {
                        println!(
                            "Local candidate {}  SHA-256 {}",
                            candidate.name, candidate.content_hash
                        );
                    }
                    for copy in report.copies {
                        println!(
                            "{} [{} / {}]  copy {:?}  library {:?}",
                            copy.name,
                            copy.agent_id,
                            copy.scope.as_str(),
                            copy.status,
                            copy.library_status
                        );
                        println!("  {}", copy.target.display());
                        for (label, changes) in [
                            ("Library to installed", copy.local_changes),
                            ("Installed to candidate", copy.candidate_changes),
                        ] {
                            if let Some(changes) = changes {
                                println!(
                                    "  {label}  +{}  ~{}  -{}",
                                    changes.added, changes.changed, changes.removed
                                );
                                for file in &changes.files {
                                    println!("    {:?} {}", file.kind, file.path.escape_default());
                                }
                                let total = changes.added + changes.changed + changes.removed;
                                if total > changes.files.len() {
                                    println!("    and {} more", total - changes.files.len());
                                }
                            }
                        }
                    }
                }
            }
            SkillsCommand::Update { .. } => {
                return Err(AgentDockError::Unsupported(
                    "automatic Skill updates are unavailable. Use skills check --source <folder> for a local comparison".into(),
                ));
            }
            SkillsCommand::Scan { path, workspace } => {
                let workspace = workspace_for(&app, workspace.as_deref())?;
                let registry = app.registry()?;
                let report = match app.skills().scan_skill(
                    &registry,
                    SkillScanRequest {
                        directory: path.clone(),
                        workspace: workspace.clone(),
                    },
                ) {
                    Ok(report) => report,
                    Err(AgentDockError::Security(_)) => {
                        let canonical = path
                            .canonicalize()
                            .map_err(|e| AgentDockError::io_path("resolve scan target", &path, e))?;
                        let report = scan_directory(&canonical, &canonical.to_string_lossy())?;
                        if !json {
                            eprintln!(
                                "note: path is outside AgentDock-managed roots; this is a read-only preview and was not stored"
                            );
                        }
                        report
                    }
                    Err(error) => return Err(error),
                };
                if json {
                    print_json(&report)?;
                } else {
                    print_scan(&report);
                }
            }
        },
        Commands::Mcp { command } => match command {
            McpCommand::List { workspace } => {
                let workspace = workspace_for(&app, workspace.as_deref())?;
                let registry = app.registry()?;
                let mcp = app.mcp()?;
                let servers = mcp.list_servers(&registry, workspace.as_deref())?;
                print_mcp_servers(&servers, json)?;
            }
            McpCommand::Import {
                file,
                agent,
                scope,
                workspace,
                yes,
            } => {
                let workspace = workspace_for(&app, workspace.as_deref())?;
                let registry = app.registry()?;
                let raw = std::fs::read_to_string(&file)
                    .map_err(|e| AgentDockError::io_path("read MCP configuration file", &file, e))?;
                let mcp = app.mcp()?;
                let preview = mcp.preview_import(&raw)?;
                let names = preview
                    .servers
                    .iter()
                    .map(|server| server.name.clone())
                    .collect::<Vec<_>>();
                let plans = mcp.plan_import(
                    &registry,
                    McpImportPlanRequest {
                        import_id: preview.import_id,
                        server_names: names,
                        agent_ids: agent,
                        scope: scope.into(),
                        workspace: workspace.clone(),
                    },
                )?;
                if dry_run || !json {
                    print_plans(&plans, json)?;
                }
                if dry_run {
                    return Ok(());
                }
                confirm("Apply the planned MCP configuration changes?", yes, json)?;
                if json {
                    let mut results = Vec::new();
                    for plan in plans {
                        results.push(mcp.execute_plan(plan)?);
                    }
                    print_json(&results)?;
                } else {
                    for plan in plans {
                        print_execution(&mcp.execute_plan(plan)?);
                    }
                }
            }
            McpCommand::Test {
                name,
                agent,
                scope,
                workspace,
            } => {
                let workspace = workspace_for(&app, workspace.as_deref())?;
                let registry = app.registry()?;
                let mcp = app.mcp()?;
                let runtime = tokio::runtime::Builder::new_multi_thread()
                    .enable_all()
                    .build()
                    .map_err(|error| AgentDockError::Internal(format!("build async runtime: {error}")))?;
                let result = runtime.block_on(mcp.test_server(
                    &registry,
                    McpTestRequest {
                        server_name: name,
                        agent_id: agent,
                        scope: scope.into(),
                        workspace,
                    },
                ))?;
                drop(runtime);
                if json {
                    print_json(&result)?;
                } else {
                    print_mcp_test(&result);
                }
                if !result.ok {
                    return Err(AgentDockError::Reported(
                        "MCP connection test failed; see the result above".into(),
                    ));
                }
            }
            McpCommand::Inspect { name } => {
                let mcp = app.mcp()?;
                match mcp.latest_test(&name)? {
                    Some(result) => {
                        if json {
                            print_json(&result)?;
                        } else {
                            print_mcp_test(&result);
                        }
                        if !result.ok {
                            return Err(AgentDockError::Reported(
                                "MCP connection test failed; see the result above".into(),
                            ));
                        }
                    }
                    None => {
                        return Err(AgentDockError::NotFound(format!(
                            "no saved test result for MCP server '{name}'; run `agentdock mcp test` first"
                        )));
                    }
                }
            }
        },
        Commands::Doctor => {
            let tools = app.diagnostics();
            if json {
                print_json(&tools)?;
            } else {
                println!("{:<12} {:<10} {:<28} PATH", "TOOL", "INSTALLED", "VERSION");
                for tool in &tools {
                    println!(
                        "{:<12} {:<10} {:<28} {}",
                        tool.id,
                        tool.installed,
                        tool.version.as_deref().unwrap_or("-"),
                        tool.path
                            .as_ref()
                            .map(|p| p.display().to_string())
                            .unwrap_or_else(|| "-".into())
                    );
                }
            }
        }
        Commands::Backup { command } => match command {
            BackupCommand::List => {
                let backups = app.list_backups()?;
                if json {
                    print_json(&backups)?;
                } else {
                    println!("{:<38} {:<20} {:<8} CREATED", "ID", "TRIGGER", "FILES");
                    for backup in &backups {
                        println!(
                            "{:<38} {:<20} {:<8} {}",
                            backup.id, backup.trigger, backup.file_count, backup.created_at
                        );
                    }
                }
            }
            BackupCommand::Create { workspace } => {
                let workspace = workspace_for(&app, workspace.as_deref())?;
                if dry_run {
                    let locations = app.config_locations(workspace.as_deref())?;
                    let files = locations
                        .into_iter()
                        .filter(|location| location.exists && location.readable)
                        .map(|location| location.path)
                        .collect::<Vec<_>>();
                    if json {
                        print_json(&files)?;
                    } else {
                        println!("Would snapshot {} existing configuration file(s):", files.len());
                        for file in files {
                            println!("- {}", file.display());
                        }
                    }
                } else {
                    let record = app.create_config_backup(workspace.as_deref())?;
                    if json {
                        print_json(&record)?;
                    } else {
                        println!("Backup {} created with {} file(s).", record.id, record.file_count);
                    }
                }
            }
            BackupCommand::Restore { id, yes } => {
                let plan = app.plan_backup_restore(&id)?;
                if dry_run || !json {
                    print_plane(&plan, json)?;
                }
                if dry_run {
                    return Ok(());
                }
                confirm(
                    "Restore this backup? Current files will be backed up first.",
                    yes,
                    json,
                )?;
                let result = app.execute_backup_restore(plan)?;
                if json {
                    print_json(&result)?;
                } else {
                    print_execution(&result);
                }
            }
            BackupCommand::Delete { id, yes } => {
                confirm("Permanently delete this backup directory?", yes, json)?;
                app.delete_backup(&id)?;
                if json {
                    print_json(&serde_json::json!({ "deleted": id }))?;
                } else {
                    println!("Deleted backup {id}.");
                }
            }
        },
    }
    Ok(())
}

fn workspace_for(app: &AgentDock, workspace: Option<&Path>) -> Result<Option<PathBuf>> {
    let Some(path) = app.effective_workspace(workspace) else {
        return Ok(None);
    };
    let canonical = path
        .canonicalize()
        .map_err(|e| AgentDockError::io_path("resolve workspace", &path, e))?;
    if !canonical.is_dir() {
        return Err(AgentDockError::InvalidInput(format!(
            "workspace is not a directory: {}",
            canonical.display()
        )));
    }
    Ok(Some(canonical))
}

fn source_from_text(source: &str) -> SkillSourceInput {
    if source.starts_with("https://") || source.starts_with("http://") {
        SkillSourceInput::GitHub {
            url: source.to_string(),
            git_ref: None,
            subdir: None,
        }
    } else if source.to_ascii_lowercase().ends_with(".zip") {
        SkillSourceInput::Zip {
            path: source.to_string(),
        }
    } else {
        SkillSourceInput::Local {
            path: source.to_string(),
        }
    }
}

fn print_json<T: Serialize + ?Sized>(value: &T) -> Result<()> {
    let text = serde_json::to_string_pretty(value)
        .map_err(|error| AgentDockError::Internal(format!("serialize JSON output: {error}")))?;
    println!("{text}");
    Ok(())
}

fn print_skills(skills: &[SkillSummary], json: bool) -> Result<()> {
    if json {
        return print_json(skills);
    }
    if skills.is_empty() {
        println!("No skills found.");
        return Ok(());
    }
    println!(
        "{:<24} {:<12} {:<12} {:<16} SOURCE",
        "NAME", "VERSION", "SECURITY", "AGENTS"
    );
    for skill in skills {
        let agents = skill
            .installations
            .iter()
            .map(|installation| installation.agent_id.as_str())
            .collect::<Vec<_>>()
            .join(",");
        println!(
            "{:<24} {:<12} {:<12} {:<16} {}",
            skill.name, skill.version_label, skill.security_status, agents, skill.source
        );
    }
    Ok(())
}

fn print_plans(plans: &[OperationPlan], json: bool) -> Result<()> {
    if json {
        return print_json(plans);
    }
    for plan in plans {
        print_plan(plan)?;
    }
    Ok(())
}

fn print_plane(plan: &OperationPlan, json: bool) -> Result<()> {
    if json {
        return print_json(plan);
    }
    print_plan(plan)
}

fn print_plan(plan: &OperationPlan) -> Result<()> {
    println!("Plan {} — {}", plan.id, plan.summary);
    println!(
        "  agents: {}",
        if plan.agent_ids.is_empty() {
            "none".into()
        } else {
            plan.agent_ids.join(", ")
        }
    );
    println!("  expires: {}", plan.expires_at);
    if let Some(report) = &plan.security_report {
        println!(
            "  security: {} finding(s), blocked={} (rules {})",
            report.findings.len(),
            report.blocked,
            report.rules_version
        );
    }
    for change in &plan.changes {
        println!(
            "  {:?} {} ({} bytes, sensitive={})",
            change.action,
            change.path.display(),
            change.size,
            change.sensitive
        );
        if let Some(diff) = &change.diff {
            let preview = diff.lines().take(18).collect::<Vec<_>>().join("\n");
            for line in preview.lines() {
                println!("    {line}");
            }
        }
    }
    for warning in &plan.warnings {
        println!("  warning: {warning}");
    }
    Ok(())
}

fn print_execution(result: &ExecutionResult) {
    println!("{} — {}", result.status, result.message);
    if !result.backup_ids.is_empty() {
        println!("  backups: {}", result.backup_ids.join(", "));
    }
    if result.rolled_back {
        println!("  rolled_back: true");
    }
}

fn print_scan(report: &agentdock_core::models::ScanReport) {
    println!(
        "Scan {} — {} file(s), {} bytes, {} skipped, rules {}",
        report.target, report.files_scanned, report.bytes_scanned, report.skipped_files, report.rules_version
    );
    if report.blocked {
        println!("BLOCKED: critical path/archive findings prevent installation.");
    }
    for finding in &report.findings {
        println!(
            "{} [{}] {} {}:{} — {}",
            finding.rule_id,
            finding.severity.as_str(),
            finding.category,
            finding.file_path,
            finding
                .line_number
                .map(|n| n.to_string())
                .unwrap_or_else(|| "-".into()),
            finding.evidence
        );
    }
}

fn print_mcp_servers(servers: &[McpServerView], json: bool) -> Result<()> {
    if json {
        return print_json(servers);
    }
    if servers.is_empty() {
        println!("No MCP servers configured.");
        return Ok(());
    }
    println!(
        "{:<22} {:<18} {:<18} {:<10} LAST TEST",
        "NAME", "TRANSPORT", "AGENTS", "ENABLED"
    );
    for server in servers {
        println!(
            "{:<22} {:<18} {:<18} {:<10} {}",
            server.name,
            server.transport.label(),
            server.target_agents.join(","),
            server.enabled,
            server
                .last_test
                .as_ref()
                .map(|test| if test.ok {
                    "ok".to_string()
                } else {
                    "failed".to_string()
                })
                .unwrap_or_else(|| "not tested".into())
        );
    }
    Ok(())
}

fn print_mcp_test(result: &agentdock_core::models::McpTestResult) {
    println!(
        "{} {} [{}] — {} ({} ms)",
        result.server_name,
        result.agent_id,
        result.transport.label(),
        if result.ok { "OK" } else { "FAILED" },
        result.total_ms
    );
    if let Some(kind) = &result.error_kind {
        println!("  error: {kind}: {}", result.message.as_deref().unwrap_or(""));
    }
    if let Some(version) = &result.protocol_version {
        println!("  protocol: {version}");
    }
    if let Some(name) = &result.server_name_reported {
        println!(
            "  server: {} {}",
            name,
            result.server_version.as_deref().unwrap_or("")
        );
    }
    if !result.capabilities.is_empty() {
        println!("  capabilities: {}", result.capabilities.join(", "));
    }
    for tool in &result.tools {
        println!(
            "  tool: {} — {}",
            tool.name,
            tool.description.as_deref().unwrap_or("")
        );
    }
    for resource in &result.resources {
        println!("  resource: {} — {}", resource.uri, resource.name);
    }
    for prompt in &result.prompts {
        println!("  prompt: {}", prompt.name);
    }
}

fn confirm(prompt: &str, yes: bool, json: bool) -> Result<()> {
    if yes {
        return Ok(());
    }
    if json || !std::io::stdin().is_terminal() {
        return Err(AgentDockError::InvalidInput(format!(
            "confirmation required ({prompt}); re-run with --yes in non-interactive mode"
        )));
    }
    print!("{prompt} [y/N] ");
    std::io::stdout()
        .flush()
        .map_err(|e| AgentDockError::io("flush prompt", e))?;
    let mut answer = String::new();
    std::io::stdin()
        .read_line(&mut answer)
        .map_err(|e| AgentDockError::io("read confirmation", e))?;
    if matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes") {
        Ok(())
    } else {
        Err(AgentDockError::Cancelled)
    }
}
