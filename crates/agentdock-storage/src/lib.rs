//! SQLite migrations and repositories. Raw credentials are never stored in
//! this database; only metadata, receipts, sanitized results, and settings.

use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use agentdock_core::models::{
    AgentDetection, AppSettings, BackupManifest, BackupRecord, FindingKind, FindingSeverity, McpTestResult,
    OperationRecord, ScanReport, SecurityFinding, SkillInstallPlanMeta, SkillInstallationView,
    SkillRemovalPlanMeta,
};
use agentdock_core::{AgentDockError, Result};
use chrono::{DateTime, Utc};
use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::Serialize;
use serde::de::DeserializeOwned;
use sha2::{Digest, Sha256};
use uuid::Uuid;

const MIGRATIONS: &[(i64, &str)] = &[(
    1,
    r#"
CREATE TABLE IF NOT EXISTS workspaces (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    root_path TEXT NOT NULL UNIQUE,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS agents (
    id TEXT PRIMARY KEY,
    adapter_id TEXT NOT NULL,
    environment_id TEXT NOT NULL DEFAULT 'native',
    version TEXT,
    detection_status TEXT NOT NULL,
    config_locations TEXT NOT NULL DEFAULT '[]',
    last_detected_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS skills (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL UNIQUE,
    description TEXT NOT NULL DEFAULT '',
    source_type TEXT,
    source_url TEXT,
    source_path TEXT,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS skill_versions (
    id TEXT PRIMARY KEY,
    skill_id TEXT NOT NULL REFERENCES skills(id) ON DELETE CASCADE,
    version_label TEXT,
    commit_sha TEXT,
    content_hash TEXT NOT NULL,
    storage_path TEXT NOT NULL,
    created_at TEXT NOT NULL,
    UNIQUE(skill_id, content_hash)
);

CREATE TABLE IF NOT EXISTS skill_installations (
    id TEXT PRIMARY KEY,
    skill_version_id TEXT NOT NULL REFERENCES skill_versions(id) ON DELETE CASCADE,
    agent_id TEXT NOT NULL,
    workspace_id TEXT REFERENCES workspaces(id) ON DELETE SET NULL,
    target_path TEXT NOT NULL,
    management_mode TEXT NOT NULL DEFAULT 'managed_copy',
    installation_hash TEXT NOT NULL,
    scope TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'active',
    installed_at TEXT NOT NULL,
    removed_at TEXT,
    UNIQUE(agent_id, target_path, installed_at)
);

CREATE UNIQUE INDEX IF NOT EXISTS idx_skill_installations_active_target
    ON skill_installations(agent_id, target_path) WHERE status = 'active';

CREATE TABLE IF NOT EXISTS mcp_servers (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL UNIQUE,
    transport TEXT,
    config_metadata TEXT NOT NULL DEFAULT '{}',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS mcp_bindings (
    id TEXT PRIMARY KEY,
    server_id TEXT NOT NULL REFERENCES mcp_servers(id) ON DELETE CASCADE,
    agent_id TEXT NOT NULL,
    workspace_id TEXT REFERENCES workspaces(id) ON DELETE SET NULL,
    enabled INTEGER NOT NULL DEFAULT 1,
    config_location TEXT NOT NULL,
    scope TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    UNIQUE(server_id, agent_id, config_location)
);

CREATE TABLE IF NOT EXISTS backups (
    id TEXT PRIMARY KEY,
    transaction_id TEXT,
    operation_id TEXT,
    source_agent TEXT,
    original_path TEXT,
    trigger TEXT NOT NULL,
    storage_path TEXT NOT NULL,
    manifest TEXT NOT NULL,
    file_count INTEGER NOT NULL DEFAULT 0,
    total_bytes INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    restore_status TEXT NOT NULL DEFAULT 'available'
);

CREATE TABLE IF NOT EXISTS operations (
    id TEXT PRIMARY KEY,
    operation_type TEXT NOT NULL,
    status TEXT NOT NULL,
    summary TEXT NOT NULL,
    progress_completed INTEGER,
    progress_total INTEGER,
    error_code TEXT,
    error_message TEXT,
    transaction_id TEXT,
    started_at TEXT NOT NULL,
    completed_at TEXT
);

CREATE TABLE IF NOT EXISTS security_scans (
    id TEXT PRIMARY KEY,
    resource_id TEXT NOT NULL,
    resource_type TEXT NOT NULL,
    target TEXT NOT NULL,
    rules_version TEXT NOT NULL,
    scanned_at TEXT NOT NULL,
    files_scanned INTEGER NOT NULL,
    bytes_scanned INTEGER NOT NULL,
    skipped_files INTEGER NOT NULL,
    blocked INTEGER NOT NULL,
    limitations TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS security_findings (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    scan_id TEXT NOT NULL REFERENCES security_scans(id) ON DELETE CASCADE,
    resource_id TEXT NOT NULL,
    resource_type TEXT NOT NULL,
    rule_id TEXT NOT NULL,
    rule_version TEXT NOT NULL,
    severity TEXT NOT NULL,
    kind TEXT NOT NULL,
    category TEXT NOT NULL,
    file_path TEXT NOT NULL,
    line_number INTEGER,
    evidence TEXT NOT NULL,
    explanation TEXT NOT NULL,
    recommendation TEXT NOT NULL,
    blocking INTEGER NOT NULL,
    created_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_security_findings_resource
    ON security_findings(resource_id);

CREATE TABLE IF NOT EXISTS settings (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS mcp_test_results (
    id TEXT PRIMARY KEY,
    server_id TEXT NOT NULL,
    server_name TEXT NOT NULL,
    agent_id TEXT NOT NULL,
    transport TEXT NOT NULL,
    ok INTEGER NOT NULL,
    result_json TEXT NOT NULL,
    tested_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_mcp_test_results_server
    ON mcp_test_results(server_name, tested_at DESC);
"#,
)];

#[derive(Clone)]
pub struct Database {
    connection: Arc<Mutex<Connection>>,
}

impl Database {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| AgentDockError::io_path("create database directory", parent, e))?;
        }
        let connection = Connection::open(path).map_err(db_error)?;
        let _ = connection.busy_timeout(Duration::from_secs(5));
        let _ = connection.pragma_update(None, "journal_mode", "WAL");
        Self::from_connection(connection)
    }

    pub fn in_memory() -> Result<Self> {
        let connection = Connection::open_in_memory().map_err(db_error)?;
        Self::from_connection(connection)
    }

    fn from_connection(connection: Connection) -> Result<Self> {
        connection
            .pragma_update(None, "foreign_keys", "ON")
            .map_err(db_error)?;
        let db = Self {
            connection: Arc::new(Mutex::new(connection)),
        };
        db.migrate()?;
        Ok(db)
    }

    fn lock(&self) -> Result<MutexGuard<'_, Connection>> {
        self.connection
            .lock()
            .map_err(|_| AgentDockError::Database("database lock was poisoned".into()))
    }

    fn migrate(&self) -> Result<()> {
        let mut connection = self.lock()?;
        connection
            .execute_batch(
                "CREATE TABLE IF NOT EXISTS schema_migrations (\
                    version INTEGER PRIMARY KEY,\
                    applied_at TEXT NOT NULL\
                );",
            )
            .map_err(db_error)?;
        for (version, sql) in MIGRATIONS {
            let exists: Option<i64> = connection
                .query_row(
                    "SELECT version FROM schema_migrations WHERE version = ?1",
                    params![version],
                    |row| row.get(0),
                )
                .optional()
                .map_err(db_error)?;
            if exists.is_some() {
                continue;
            }
            let transaction = connection.transaction().map_err(db_error)?;
            transaction.execute_batch(sql).map_err(db_error)?;
            transaction
                .execute(
                    "INSERT INTO schema_migrations(version, applied_at) VALUES (?1, ?2)",
                    params![version, Utc::now().to_rfc3339()],
                )
                .map_err(db_error)?;
            transaction.commit().map_err(db_error)?;
        }
        Ok(())
    }

    // ---- settings -------------------------------------------------------

    pub fn get_setting<T: DeserializeOwned>(&self, key: &str) -> Result<Option<T>> {
        let connection = self.lock()?;
        let value: Option<String> = connection
            .query_row("SELECT value FROM settings WHERE key = ?1", params![key], |row| {
                row.get(0)
            })
            .optional()
            .map_err(db_error)?;
        match value {
            Some(value) => serde_json::from_str(&value)
                .map(Some)
                .map_err(|error| AgentDockError::Database(format!("invalid setting '{key}': {error}"))),
            None => Ok(None),
        }
    }

    pub fn set_setting<T: Serialize>(&self, key: &str, value: &T) -> Result<()> {
        let serialized = serde_json::to_string(value)
            .map_err(|error| AgentDockError::Database(format!("serialize setting '{key}': {error}")))?;
        let connection = self.lock()?;
        connection
            .execute(
                "INSERT INTO settings(key, value, updated_at) VALUES (?1, ?2, ?3)\
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
                params![key, serialized, Utc::now().to_rfc3339()],
            )
            .map_err(db_error)?;
        Ok(())
    }

    pub fn get_settings(&self) -> Result<AppSettings> {
        Ok(self
            .get_setting::<AppSettings>("app_settings")?
            .unwrap_or_default())
    }

    pub fn save_settings(&self, settings: &AppSettings) -> Result<()> {
        settings.validate()?;
        self.set_setting("app_settings", settings)
    }

    // ---- agents ---------------------------------------------------------

    pub fn record_agent_detection(
        &self,
        detection: &AgentDetection,
        config_locations_json: &str,
    ) -> Result<()> {
        let connection = self.lock()?;
        connection
            .execute(
                "INSERT INTO agents(id, adapter_id, environment_id, version, detection_status, config_locations, last_detected_at)\
                 VALUES (?1, ?2, 'native', ?3, ?4, ?5, ?6)\
                 ON CONFLICT(id) DO UPDATE SET version = excluded.version, detection_status = excluded.detection_status,\
                    config_locations = excluded.config_locations, last_detected_at = excluded.last_detected_at",
                params![
                    detection.agent_id,
                    detection.agent_id,
                    detection.cli_version,
                    serde_json::to_string(&detection.status).unwrap_or_else(|_| "\"unknown\"".into()),
                    config_locations_json,
                    detection.detected_at.to_rfc3339(),
                ],
            )
            .map_err(db_error)?;
        Ok(())
    }

    pub fn ensure_agent_stub(&self, agent_id: &str) -> Result<()> {
        let connection = self.lock()?;
        connection
            .execute(
                "INSERT OR IGNORE INTO agents(id, adapter_id, environment_id, version, detection_status, config_locations, last_detected_at)\
                 VALUES (?1, ?1, 'native', NULL, '\"unknown\"', '[]', ?2)",
                params![agent_id, Utc::now().to_rfc3339()],
            )
            .map_err(db_error)?;
        Ok(())
    }

    // ---- operations -----------------------------------------------------

    pub fn begin_operation(&self, operation_type: &str, summary: &str) -> Result<OperationRecord> {
        let now = Utc::now();
        let record = OperationRecord {
            id: Uuid::new_v4().to_string(),
            operation_type: operation_type.to_string(),
            status: "running".into(),
            summary: summary.to_string(),
            progress_completed: None,
            progress_total: None,
            error_code: None,
            error_message: None,
            transaction_id: None,
            started_at: now,
            completed_at: None,
        };
        let connection = self.lock()?;
        connection
            .execute(
                "INSERT INTO operations(id, operation_type, status, summary, started_at) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![record.id, record.operation_type, record.status, record.summary, record.started_at.to_rfc3339()],
            )
            .map_err(db_error)?;
        Ok(record)
    }

    // Mirrors the operation row fields updated by the final SQL statement.
    #[allow(clippy::too_many_arguments)]
    pub fn finish_operation(
        &self,
        id: &str,
        status: &str,
        error_code: Option<&str>,
        error_message: Option<&str>,
        transaction_id: Option<&str>,
        progress_completed: Option<u64>,
        progress_total: Option<u64>,
    ) -> Result<()> {
        let connection = self.lock()?;
        connection
            .execute(
                "UPDATE operations SET status = ?2, error_code = ?3, error_message = ?4, transaction_id = ?5,\
                 progress_completed = ?6, progress_total = ?7, completed_at = ?8 WHERE id = ?1",
                params![
                    id,
                    status,
                    error_code,
                    error_message,
                    transaction_id,
                    progress_completed.map(|v| v as i64),
                    progress_total.map(|v| v as i64),
                    Utc::now().to_rfc3339(),
                ],
            )
            .map_err(db_error)?;
        Ok(())
    }

    pub fn list_operations(&self, limit: u32) -> Result<Vec<OperationRecord>> {
        let connection = self.lock()?;
        let mut statement = connection
            .prepare(
                "SELECT id, operation_type, status, summary, progress_completed, progress_total, error_code,\
                    error_message, transaction_id, started_at, completed_at FROM operations ORDER BY started_at DESC LIMIT ?1",
            )
            .map_err(db_error)?;
        let rows = statement
            .query_map(params![limit as i64], row_to_operation)
            .map_err(db_error)?;
        rows.collect::<std::result::Result<Vec<_>, _>>().map_err(db_error)
    }

    // ---- workspaces -----------------------------------------------------

    pub fn ensure_workspace(&self, root: &Path, name: Option<&str>) -> Result<String> {
        let root_string = root.to_string_lossy().to_string();
        let connection = self.lock()?;
        if let Some(id) = connection
            .query_row(
                "SELECT id FROM workspaces WHERE root_path = ?1",
                params![root_string],
                |row| row.get::<_, String>(0),
            )
            .optional()
            .map_err(db_error)?
        {
            return Ok(id);
        }
        let id = Uuid::new_v4().to_string();
        let fallback = root
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("workspace")
            .to_string();
        connection
            .execute(
                "INSERT INTO workspaces(id, name, root_path, created_at) VALUES (?1, ?2, ?3, ?4)",
                params![
                    id,
                    name.unwrap_or(&fallback),
                    root_string,
                    Utc::now().to_rfc3339()
                ],
            )
            .map_err(db_error)?;
        Ok(id)
    }

    // ---- skills and installations --------------------------------------

    pub fn ensure_skill(
        &self,
        name: &str,
        description: &str,
        source_type: &str,
        source_url: Option<&str>,
        source_path: Option<&str>,
    ) -> Result<String> {
        let id = format!("skill-{}", short_hash(name.as_bytes()));
        let connection = self.lock()?;
        connection
            .execute(
                "INSERT INTO skills(id, name, description, source_type, source_url, source_path, created_at)\
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)\
                 ON CONFLICT(id) DO UPDATE SET description = excluded.description,\
                    source_type = COALESCE(excluded.source_type, skills.source_type),\
                    source_url = COALESCE(excluded.source_url, skills.source_url),\
                    source_path = COALESCE(excluded.source_path, skills.source_path)",
                params![
                    id,
                    name,
                    description,
                    source_type,
                    source_url,
                    source_path,
                    Utc::now().to_rfc3339()
                ],
            )
            .map_err(db_error)?;
        Ok(id)
    }

    pub fn ensure_skill_version(
        &self,
        skill_id: &str,
        version_label: Option<&str>,
        content_hash: &str,
        storage_path: &str,
    ) -> Result<String> {
        let connection = self.lock()?;
        if let Some(id) = connection
            .query_row(
                "SELECT id FROM skill_versions WHERE skill_id = ?1 AND content_hash = ?2",
                params![skill_id, content_hash],
                |row| row.get::<_, String>(0),
            )
            .optional()
            .map_err(db_error)?
        {
            return Ok(id);
        }
        let id = Uuid::new_v4().to_string();
        connection
            .execute(
                "INSERT INTO skill_versions(id, skill_id, version_label, content_hash, storage_path, created_at)\
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![id, skill_id, version_label, content_hash, storage_path, Utc::now().to_rfc3339()],
            )
            .map_err(db_error)?;
        Ok(id)
    }

    /// Record a successful install plan. Returns active installation IDs.
    pub fn record_skill_installs(
        &self,
        meta: &SkillInstallPlanMeta,
        description: &str,
        source_type: &str,
        source_url: Option<&str>,
        source_path: Option<&str>,
    ) -> Result<Vec<String>> {
        let skill_id = format!("skill-{}", short_hash(meta.skill_name.as_bytes()));
        let now = Utc::now().to_rfc3339();
        let mut connection = self.lock()?;
        let transaction = connection.transaction().map_err(db_error)?;

        transaction
            .execute(
                "INSERT INTO skills(id, name, description, source_type, source_url, source_path, created_at)\
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)\
                 ON CONFLICT(id) DO UPDATE SET description = excluded.description,\
                    source_type = COALESCE(excluded.source_type, skills.source_type),\
                    source_url = COALESCE(excluded.source_url, skills.source_url),\
                    source_path = COALESCE(excluded.source_path, skills.source_path)",
                params![
                    skill_id,
                    meta.skill_name,
                    description,
                    source_type,
                    source_url,
                    source_path,
                    now
                ],
            )
            .map_err(db_error)?;

        let version_id: String = match transaction
            .query_row(
                "SELECT id FROM skill_versions WHERE skill_id = ?1 AND content_hash = ?2",
                params![skill_id, meta.content_hash],
                |row| row.get(0),
            )
            .optional()
            .map_err(db_error)?
        {
            Some(id) => id,
            None => {
                let id = Uuid::new_v4().to_string();
                transaction
                    .execute(
                        "INSERT INTO skill_versions(id, skill_id, version_label, content_hash, storage_path, created_at)\
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                        params![
                            id,
                            skill_id,
                            meta.version_label,
                            meta.content_hash,
                            source_path.unwrap_or_default(),
                            now
                        ],
                    )
                    .map_err(db_error)?;
                id
            }
        };

        let mut ids = Vec::new();
        for target in &meta.installs {
            transaction
                .execute(
                    "INSERT OR IGNORE INTO agents(id, adapter_id, environment_id, version, detection_status, config_locations, last_detected_at)\
                     VALUES (?1, ?1, 'native', NULL, '\"unknown\"', '[]', ?2)",
                    params![target.agent_id, now],
                )
                .map_err(db_error)?;
            let workspace_id = match target.workspace.as_deref() {
                Some(root) => {
                    let root_string = root.to_string_lossy().to_string();
                    match transaction
                        .query_row(
                            "SELECT id FROM workspaces WHERE root_path = ?1",
                            params![root_string],
                            |row| row.get::<_, String>(0),
                        )
                        .optional()
                        .map_err(db_error)?
                    {
                        Some(id) => Some(id),
                        None => {
                            let id = Uuid::new_v4().to_string();
                            let name = root
                                .file_name()
                                .and_then(|n| n.to_str())
                                .unwrap_or("workspace")
                                .to_string();
                            transaction
                                .execute(
                                    "INSERT INTO workspaces(id, name, root_path, created_at) VALUES (?1, ?2, ?3, ?4)",
                                    params![id, name, root_string, now],
                                )
                                .map_err(db_error)?;
                            Some(id)
                        }
                    }
                }
                None => None,
            };
            let target_string = target.target_path.to_string_lossy().to_string();
            if let Some(existing) = transaction
                .query_row(
                    "SELECT id FROM skill_installations WHERE agent_id = ?1 AND target_path = ?2 AND status = 'active'",
                    params![target.agent_id, target_string],
                    |row| row.get::<_, String>(0),
                )
                .optional()
                .map_err(db_error)?
            {
                transaction
                    .execute(
                        "UPDATE skill_installations SET skill_version_id = ?2, installation_hash = ?3,\
                         scope = ?4, workspace_id = ?5, installed_at = ?6 WHERE id = ?1",
                        params![
                            existing,
                            version_id,
                            meta.content_hash,
                            target.scope.as_str(),
                            workspace_id,
                            now
                        ],
                    )
                    .map_err(db_error)?;
                ids.push(existing);
                continue;
            }
            let id = Uuid::new_v4().to_string();
            transaction
                .execute(
                    "INSERT INTO skill_installations(id, skill_version_id, agent_id, workspace_id, target_path,\
                        management_mode, installation_hash, scope, status, installed_at)\
                     VALUES (?1, ?2, ?3, ?4, ?5, 'managed_copy', ?6, ?7, 'active', ?8)",
                    params![
                        id,
                        version_id,
                        target.agent_id,
                        workspace_id,
                        target_string,
                        meta.content_hash,
                        target.scope.as_str(),
                        now
                    ],
                )
                .map_err(db_error)?;
            ids.push(id);
        }
        transaction.commit().map_err(db_error)?;
        Ok(ids)
    }

    pub fn active_installation_for(
        &self,
        agent_id: &str,
        target_path: &Path,
    ) -> Result<Option<SkillInstallationView>> {
        let target_string = target_path.to_string_lossy().to_string();
        let connection = self.lock()?;
        connection
            .query_row(
                &format!("{INSTALLATION_VIEW_SQL} WHERE i.agent_id = ?1 AND i.target_path = ?2 AND i.status = 'active'"),
                params![agent_id, target_string],
                row_to_installation,
            )
            .optional()
            .map_err(db_error)
    }

    pub fn list_skill_installations(&self) -> Result<Vec<SkillInstallationView>> {
        let connection = self.lock()?;
        let mut statement = connection
            .prepare(&format!(
                "{INSTALLATION_VIEW_SQL} WHERE i.status = 'active' ORDER BY i.installed_at DESC"
            ))
            .map_err(db_error)?;
        let rows = statement.query_map([], row_to_installation).map_err(db_error)?;
        rows.collect::<std::result::Result<Vec<_>, _>>().map_err(db_error)
    }

    pub fn mark_installations_removed(&self, meta: &SkillRemovalPlanMeta) -> Result<usize> {
        let connection = self.lock()?;
        let mut updated = 0usize;
        for target in &meta.removals {
            let target_string = target.target_path.to_string_lossy().to_string();
            updated += connection
                .execute(
                    "UPDATE skill_installations SET status = 'removed', removed_at = ?3\
                     WHERE agent_id = ?1 AND target_path = ?2 AND status = 'active'",
                    params![target.agent_id, target_string, Utc::now().to_rfc3339()],
                )
                .map_err(db_error)?;
        }
        Ok(updated)
    }

    // ---- backups --------------------------------------------------------

    pub fn record_backup(
        &self,
        manifest: &BackupManifest,
        storage_path: &Path,
        manifest_path: &Path,
    ) -> Result<BackupRecord> {
        let record = BackupRecord {
            id: manifest.id.clone(),
            transaction_id: manifest.transaction_id.clone(),
            operation_id: manifest.operation_id.clone(),
            source_agent: manifest.source_agent.clone(),
            original_path: manifest
                .entries
                .first()
                .map(|entry| entry.original_path.to_string_lossy().to_string()),
            trigger: manifest.trigger.clone(),
            file_count: manifest.entries.len(),
            total_bytes: manifest.total_bytes,
            created_at: manifest.created_at,
            restore_status: "available".into(),
            manifest_path: manifest_path.to_path_buf(),
            storage_path: storage_path.to_path_buf(),
        };
        let connection = self.lock()?;
        connection
            .execute(
                "INSERT OR REPLACE INTO backups(id, transaction_id, operation_id, source_agent, original_path, trigger,\
                    storage_path, manifest, file_count, total_bytes, created_at, restore_status)\
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
                params![
                    record.id,
                    record.transaction_id,
                    record.operation_id,
                    record.source_agent,
                    record.original_path,
                    record.trigger,
                    record.storage_path.to_string_lossy().to_string(),
                    serde_json::to_string(manifest).unwrap_or_else(|_| "{}".into()),
                    record.file_count as i64,
                    record.total_bytes as i64,
                    record.created_at.to_rfc3339(),
                    record.restore_status,
                ],
            )
            .map_err(db_error)?;
        Ok(record)
    }

    pub fn list_backups(&self) -> Result<Vec<BackupRecord>> {
        let connection = self.lock()?;
        let mut statement = connection
            .prepare(
                "SELECT id, transaction_id, operation_id, source_agent, original_path, trigger, file_count, total_bytes, created_at, restore_status, storage_path, storage_path FROM backups ORDER BY created_at DESC",
            )
            .map_err(db_error)?;
        let rows = statement.query_map([], row_to_backup).map_err(db_error)?;
        rows.collect::<std::result::Result<Vec<_>, _>>().map_err(db_error)
    }

    pub fn get_backup_manifest(&self, id: &str) -> Result<BackupManifest> {
        let connection = self.lock()?;
        let manifest: Option<String> = connection
            .query_row("SELECT manifest FROM backups WHERE id = ?1", params![id], |row| {
                row.get(0)
            })
            .optional()
            .map_err(db_error)?;
        let manifest =
            manifest.ok_or_else(|| AgentDockError::NotFound(format!("backup '{id}' not found")))?;
        serde_json::from_str(&manifest)
            .map_err(|error| AgentDockError::Database(format!("invalid backup manifest: {error}")))
    }

    pub fn set_backup_restore_status(&self, id: &str, status: &str) -> Result<()> {
        let connection = self.lock()?;
        connection
            .execute(
                "UPDATE backups SET restore_status = ?2 WHERE id = ?1",
                params![id, status],
            )
            .map_err(db_error)?;
        Ok(())
    }

    // ---- security -------------------------------------------------------

    pub fn replace_security_scan(
        &self,
        resource_id: &str,
        resource_type: &str,
        report: &ScanReport,
    ) -> Result<()> {
        let mut connection = self.lock()?;
        let transaction = connection.transaction().map_err(db_error)?;
        let scan_id = Uuid::new_v4().to_string();
        transaction
            .execute(
                "INSERT INTO security_scans(id, resource_id, resource_type, target, rules_version, scanned_at,\
                    files_scanned, bytes_scanned, skipped_files, blocked, limitations)\
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                params![
                    scan_id,
                    resource_id,
                    resource_type,
                    report.target,
                    report.rules_version,
                    report.scanned_at.to_rfc3339(),
                    report.files_scanned as i64,
                    report.bytes_scanned as i64,
                    report.skipped_files as i64,
                    report.blocked as i64,
                    serde_json::to_string(&report.limitations).unwrap_or_else(|_| "[]".into()),
                ],
            )
            .map_err(db_error)?;
        transaction
            .execute(
                "DELETE FROM security_findings WHERE resource_id = ?1",
                params![resource_id],
            )
            .map_err(db_error)?;
        for finding in &report.findings {
            transaction
                .execute(
                    "INSERT INTO security_findings(scan_id, resource_id, resource_type, rule_id, rule_version, severity,\
                        kind, category, file_path, line_number, evidence, explanation, recommendation, blocking, created_at)\
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
                    params![
                        scan_id,
                        resource_id,
                        resource_type,
                        finding.rule_id,
                        finding.rule_version,
                        serde_json::to_string(&finding.severity).unwrap_or_else(|_| "\"informational\"".into()),
                        serde_json::to_string(&finding.kind).unwrap_or_else(|_| "\"heuristic\"".into()),
                        finding.category,
                        finding.file_path,
                        finding.line_number.map(|v| v as i64),
                        finding.evidence,
                        finding.explanation,
                        finding.recommendation,
                        finding.blocking as i64,
                        Utc::now().to_rfc3339(),
                    ],
                )
                .map_err(db_error)?;
        }
        transaction.commit().map_err(db_error)?;
        Ok(())
    }

    pub fn list_security_findings(&self) -> Result<Vec<SecurityFinding>> {
        let connection = self.lock()?;
        let mut statement = connection
            .prepare(
                "SELECT rule_id, rule_version, severity, kind, category, file_path, line_number, evidence,\
                    explanation, recommendation, blocking FROM security_findings ORDER BY id DESC",
            )
            .map_err(db_error)?;
        let rows = statement
            .query_map([], |row| {
                let severity: String = row.get(2)?;
                let kind: String = row.get(3)?;
                Ok(SecurityFinding {
                    rule_id: row.get(0)?,
                    rule_version: row.get(1)?,
                    severity: parse_severity(&severity),
                    kind: parse_kind(&kind),
                    category: row.get(4)?,
                    file_path: row.get(5)?,
                    line_number: row.get::<_, Option<i64>>(6)?.map(|v| v as u32),
                    evidence: row.get(7)?,
                    explanation: row.get(8)?,
                    recommendation: row.get(9)?,
                    blocking: row.get::<_, i64>(10)? != 0,
                })
            })
            .map_err(db_error)?;
        rows.collect::<std::result::Result<Vec<_>, _>>().map_err(db_error)
    }

    /// Latest scan status for a resource: `(blocked, finding_count)`.
    pub fn latest_scan_status(&self, resource_id: &str) -> Result<Option<(bool, usize)>> {
        let connection = self.lock()?;
        let row = connection
            .query_row(
                "SELECT s.blocked, (SELECT COUNT(*) FROM security_findings f WHERE f.scan_id = s.id) \
                 FROM security_scans s WHERE s.resource_id = ?1 ORDER BY s.scanned_at DESC LIMIT 1",
                params![resource_id],
                |row| Ok((row.get::<_, i64>(0)? != 0, row.get::<_, i64>(1)? as usize)),
            )
            .optional()
            .map_err(db_error)?;
        Ok(row)
    }

    pub fn delete_backup_record(&self, id: &str) -> Result<Option<BackupRecord>> {
        let connection = self.lock()?;
        let existing = connection
            .query_row(
                "SELECT id, transaction_id, operation_id, source_agent, original_path, trigger, file_count, total_bytes, created_at, restore_status, storage_path, storage_path FROM backups WHERE id = ?1",
                params![id],
                row_to_backup,
            )
            .optional()
            .map_err(db_error)?;
        if existing.is_some() {
            connection
                .execute("DELETE FROM backups WHERE id = ?1", params![id])
                .map_err(db_error)?;
        }
        Ok(existing)
    }

    pub fn latest_scan_time(&self) -> Result<Option<DateTime<Utc>>> {
        let connection = self.lock()?;
        let value: Option<String> = connection
            .query_row(
                "SELECT scanned_at FROM security_scans ORDER BY scanned_at DESC LIMIT 1",
                [],
                |row| row.get(0),
            )
            .optional()
            .map_err(db_error)?;
        Ok(value
            .and_then(|v| DateTime::parse_from_rfc3339(&v).ok())
            .map(|d| d.with_timezone(&Utc)))
    }

    // ---- MCP test results ----------------------------------------------

    pub fn save_mcp_test(&self, result: &McpTestResult) -> Result<()> {
        let connection = self.lock()?;
        connection
            .execute(
                "INSERT INTO mcp_test_results(id, server_id, server_name, agent_id, transport, ok, result_json, tested_at)\
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    Uuid::new_v4().to_string(),
                    result.server_id,
                    result.server_name,
                    result.agent_id,
                    serde_json::to_string(&result.transport).unwrap_or_else(|_| "\"stdio\"".into()),
                    result.ok as i64,
                    serde_json::to_string(result).unwrap_or_else(|_| "{}".into()),
                    result.tested_at.to_rfc3339(),
                ],
            )
            .map_err(db_error)?;
        Ok(())
    }

    pub fn latest_mcp_test_for(&self, server_name: &str) -> Result<Option<McpTestResult>> {
        let connection = self.lock()?;
        let value: Option<String> = connection
            .query_row(
                "SELECT result_json FROM mcp_test_results WHERE server_name = ?1 ORDER BY tested_at DESC LIMIT 1",
                params![server_name],
                |row| row.get(0),
            )
            .optional()
            .map_err(db_error)?;
        match value {
            Some(json) => serde_json::from_str(&json)
                .map(Some)
                .map_err(|error| AgentDockError::Database(format!("invalid MCP test result: {error}"))),
            None => Ok(None),
        }
    }

    // ---- counts ---------------------------------------------------------

    pub fn count_security_findings(&self) -> Result<(usize, usize)> {
        let connection = self.lock()?;
        let total: i64 = connection
            .query_row("SELECT COUNT(*) FROM security_findings", [], |row| row.get(0))
            .map_err(db_error)?;
        let critical: i64 = connection
            .query_row(
                "SELECT COUNT(*) FROM security_findings WHERE severity = '\"critical\"' OR severity = 'critical'",
                [],
                |row| row.get(0),
            )
            .map_err(db_error)?;
        Ok((total as usize, critical as usize))
    }

    pub fn count_backups(&self) -> Result<usize> {
        let connection = self.lock()?;
        let count: i64 = connection
            .query_row("SELECT COUNT(*) FROM backups", [], |row| row.get(0))
            .map_err(db_error)?;
        Ok(count as usize)
    }
}

const INSTALLATION_VIEW_SQL: &str = "SELECT i.id, i.skill_version_id, s.name, v.version_label, s.source_type, s.source_url, v.content_hash, i.agent_id, i.scope, i.target_path, i.management_mode, i.status, i.installed_at, w.root_path FROM skill_installations i JOIN skill_versions v ON v.id = i.skill_version_id JOIN skills s ON s.id = v.skill_id LEFT JOIN workspaces w ON w.id = i.workspace_id";

fn row_to_installation(row: &Row<'_>) -> rusqlite::Result<SkillInstallationView> {
    let scope: String = row.get(8)?;
    let installed_at: String = row.get(12)?;
    Ok(SkillInstallationView {
        id: row.get(0)?,
        skill_id: row.get(1)?,
        name: row.get(2)?,
        version: row.get(3)?,
        source_type: row.get::<_, Option<String>>(4)?.unwrap_or_else(|| "local".into()),
        source_url: row.get(5)?,
        version_label: row.get(3)?,
        content_hash: row.get(6)?,
        agent_id: row.get(7)?,
        scope: parse_scope(&scope),
        workspace: row.get::<_, Option<String>>(13)?.map(std::path::PathBuf::from),
        target_path: std::path::PathBuf::from(row.get::<_, String>(9)?),
        management_mode: row.get(10)?,
        status: row.get(11)?,
        installed_at: DateTime::parse_from_rfc3339(&installed_at)
            .ok()
            .map(|d| d.with_timezone(&Utc)),
    })
}

fn row_to_operation(row: &Row<'_>) -> rusqlite::Result<OperationRecord> {
    let started: String = row.get(9)?;
    let completed: Option<String> = row.get(10)?;
    Ok(OperationRecord {
        id: row.get(0)?,
        operation_type: row.get(1)?,
        status: row.get(2)?,
        summary: row.get(3)?,
        progress_completed: row.get::<_, Option<i64>>(4)?.map(|v| v as u64),
        progress_total: row.get::<_, Option<i64>>(5)?.map(|v| v as u64),
        error_code: row.get(6)?,
        error_message: row.get(7)?,
        transaction_id: row.get(8)?,
        started_at: DateTime::parse_from_rfc3339(&started)
            .ok()
            .map(|d| d.with_timezone(&Utc))
            .unwrap_or_else(Utc::now),
        completed_at: completed
            .and_then(|v| DateTime::parse_from_rfc3339(&v).ok())
            .map(|d| d.with_timezone(&Utc)),
    })
}

fn row_to_backup(row: &Row<'_>) -> rusqlite::Result<BackupRecord> {
    let created: String = row.get(8)?;
    let storage: String = row.get(10)?;
    let manifest_path: String = row.get(11)?;
    Ok(BackupRecord {
        id: row.get(0)?,
        transaction_id: row.get(1)?,
        operation_id: row.get(2)?,
        source_agent: row.get(3)?,
        original_path: row.get(4)?,
        trigger: row.get(5)?,
        file_count: row.get::<_, i64>(6)? as usize,
        total_bytes: row.get::<_, i64>(7)? as u64,
        created_at: DateTime::parse_from_rfc3339(&created)
            .ok()
            .map(|d| d.with_timezone(&Utc))
            .unwrap_or_else(Utc::now),
        restore_status: row.get(9)?,
        storage_path: std::path::PathBuf::from(storage),
        manifest_path: std::path::PathBuf::from(manifest_path),
    })
}

fn parse_severity(raw: &str) -> FindingSeverity {
    let value = raw.trim_matches('"');
    match value {
        "critical" => FindingSeverity::Critical,
        "high" => FindingSeverity::High,
        "medium" => FindingSeverity::Medium,
        "low" => FindingSeverity::Low,
        _ => FindingSeverity::Informational,
    }
}

fn parse_kind(raw: &str) -> FindingKind {
    let value = raw.trim_matches('"');
    match value {
        "confirmed" => FindingKind::Confirmed,
        "unscanned" => FindingKind::Unscanned,
        "unsupported" => FindingKind::Unsupported,
        _ => FindingKind::Heuristic,
    }
}

fn parse_scope(raw: &str) -> agentdock_core::models::Scope {
    match raw {
        "project" => agentdock_core::models::Scope::Project,
        "local" => agentdock_core::models::Scope::Local,
        _ => agentdock_core::models::Scope::Global,
    }
}

fn short_hash(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    hex::encode(&digest[..8])
}

fn db_error(error: rusqlite::Error) -> AgentDockError {
    AgentDockError::Database(error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use agentdock_core::models::{AppSettings, Scope, SkillInstallPlanTarget};

    #[test]
    fn migrations_and_settings_roundtrip() {
        let db = Database::in_memory().expect("db");
        let settings = AppSettings {
            theme: "light".into(),
            language: "en".into(),
            ..AppSettings::default()
        };
        db.save_settings(&settings).expect("save");
        let loaded = db.get_settings().expect("load");
        assert_eq!(loaded.theme, "light");
        assert_eq!(loaded.language, "en");
    }

    #[test]
    fn records_skill_install_and_removal() {
        let db = Database::in_memory().expect("db");
        db.ensure_agent_stub("codex").expect("agent");
        let meta = SkillInstallPlanMeta {
            skill_name: "sample".into(),
            content_hash: "abc123".into(),
            version_label: Some("1.0.0".into()),
            installs: vec![SkillInstallPlanTarget {
                agent_id: "codex".into(),
                scope: Scope::Global,
                workspace: None,
                target_path: std::path::PathBuf::from("/tmp/skills/sample"),
            }],
        };
        let ids = db
            .record_skill_installs(&meta, "desc", "local", None, Some("/tmp/library"))
            .expect("record");
        assert_eq!(ids.len(), 1);
        let active = db.list_skill_installations().expect("list");
        assert_eq!(active.len(), 1);
        assert_eq!(active[0].name, "sample");
        let removal = SkillRemovalPlanMeta {
            skill_name: "sample".into(),
            removals: vec![agentdock_core::models::SkillRemovalPlanTarget {
                agent_id: "codex".into(),
                scope: Scope::Global,
                workspace: None,
                target_path: std::path::PathBuf::from("/tmp/skills/sample"),
            }],
        };
        assert_eq!(db.mark_installations_removed(&removal).expect("remove"), 1);
        assert!(db.list_skill_installations().expect("list").is_empty());
    }

    #[test]
    fn operations_and_agents_are_recorded() {
        let db = Database::in_memory().expect("db");
        let op = db.begin_operation("detect", "detect agents").expect("begin");
        db.finish_operation(&op.id, "completed", None, None, None, Some(1), Some(1))
            .expect("finish");
        let operations = db.list_operations(10).expect("list");
        assert_eq!(operations.len(), 1);
        assert_eq!(operations[0].status, "completed");
    }
}
