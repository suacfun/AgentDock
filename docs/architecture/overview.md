# Architecture overview

Status: Phase 0/1 baseline, 2026-12-27.

## Product shape

AgentDock is one local-first desktop manager plus an independent CLI. Both compose the same Rust crates. React renders state and intents; it never owns installation, removal, configuration, backup, or recovery rules. Tauri exposes only typed, validated commands; there is no generic shell or arbitrary file-write command.

```
React UI (apps/desktop)
        │ Tauri invoke (typed, validated)
        ▼
Tauri host (apps/desktop/src-tauri) ────── agentdock CLI
        │                                      │
        └──────────────┬───────────────────────┘
                       ▼
            Rust service crates
   core · adapters · skills · mcp · security
   config · backup · storage
                       │
        filesystem + SQLite + OS facilities
```

## Crate boundaries

| Crate | Responsibility | Must not do |
| --- | --- | --- |
| `agentdock-core` | Domain models, error codes, `AgentAdapter` contract, data paths, skill metadata parser, hash utilities | Depend on Tauri, React, or concrete adapters |
| `agentdock-adapters` | Codex, Claude Code, Cursor, Gemini CLI, and OpenCode detection, locations, capability declarations, config read/write format conversion | Invent unverified paths; write global SQLite tables |
| `agentdock-security` | Safe path checks, ZIP path/size/symlink checks, static scanning rules and reports | Execute bundled scripts or claim a safety guarantee |
| `agentdock-config` | Read and minimally modify JSON/JSONC/TOML, diff and redaction helpers | Perform unbacked writes; own business plans |
| `agentdock-storage` | SQLite migrations, agents/skills/MCP/backups/settings/operation history | Store raw credentials |
| `agentdock-backup` | Backup store, restore manifests, transaction engine, rollback and conflict detection | Let callers skip backups |
| `agentdock-skills` | Source inspection, library import, install/remove/distribute plans and execution | Execute skill scripts; bypass backup transactions |
| `agentdock-mcp` | Unified MCP model, import/export, config change planning, `rmcp` connection test and capability discovery | Call MCP tools during connection tests |
| `agentdock-app` | Facade composing settings, registry, Skills, MCP, backups, diagnostics, dashboard, and secure skill-file access for desktop and CLI | Depend on Tauri, React, or CLI-specific types |
| `agentdock-cli` | Scriptable commands, exit codes, JSON output, dry-run/plan confirmation | Duplicate business rules from services |
| Desktop host | Window, IPC validation, event emission, state container | Reimplement core logic |
| React app | Views, command palette, i18n, theme, task/dialog/toast presentation | Read arbitrary files or call shell |

The shared Rust services are the source of truth. `agentdock-core` holds shared types and trait definitions but deliberately does not depend on higher-level crates.

## Data paths

The application home is resolved once in `agentdock-core::paths`:

- `AGENTDOCK_HOME` when set — used by tests and advanced users.
- Windows: `%APPDATA%\AgentDock`.
- macOS: `~/Library/Application Support/AgentDock`.
- Linux: `$XDG_DATA_HOME/agentdock` or `~/.local/share/agentdock`.

Inside it:

```
agentdock.db                  SQLite database (WAL, foreign keys)
library/skills/<hash>/        immutable content-addressed skill copies
backups/<backup-id>/          file copies + manifest.json
logs/                         structured log files (redacted)
cache/staging/<id>/           temporary source downloads/extractions
```

Agent configuration is **never** stored only in the AgentDock database. The filesystem remains owned by each agent. SQLite stores metadata, relationships, history, and receipts.

## Core flow: plan → execute

All file mutations use the same two-phase contract:

1. Build an `OperationPlan` from the observed disk state. Each change includes target path, operation, expected original hash, new bytes or source, a preview diff, and whether the bytes are sensitive.
2. The plan gets a UUID, creation time, short expiry (15 minutes in 0.1), and is kept server-side. The frontend receives a preview, not the full executable plan.
3. `execute(plan_id)` revalidates expiry and every original hash, and rejects concurrent modification.
4. The transaction engine creates backups, writes same-directory temp files, verifies new hashes, atomically replaces files where supported, and updates receipts.
5. Any failure triggers rollback of the changes made so far. The database operation record ends in `rolled_back` or `failed`.
6. The frontend refreshes from the filesystem and database; it never assumes success from the request completing.

Skill installs additionally require a passing security scan for path traversal/archive integrity before a plan can be built.

## Agent adapter contract

`agentdock_core::adapter::AgentAdapter` exposes:

- identity and display name;
- `detect()` → installation/configuration status, CLI version/path, evidence;
- `capabilities()` → global/project skills, MCP stdio/HTTP/legacy SSE, native disable, settings/capabilities;
- skill and configuration location discovery, optionally scoped to a workspace;
- skill listing via shared parser;
- read MCP configuration;
- config validation;
- plan helpers for install/remove/config changes where the adapter knows the target format.

Adapters are pure domain code. File system effects are observable to tests by injecting `home`, `workspace`, and optional custom paths. Detection never proves installation from a single directory's existence.

## AgentDock library and distribution

- A source inspection accepts a local directory, ZIP, or GitHub repository/subdirectory, creates an isolated staging copy, finds all `SKILL.md` roots, and returns candidates.
- Planning imports the selected candidate into `library/skills/<content-hash>/`, scans it, parses metadata, and builds one copy plan per target agent.
- A skill can be distributed from the library to additional agents without re-downloading.
- Agent installs are copies. Symlink/hardlink strategies are intentionally not enabled in 0.1.
- Installations record target path, content hash, scope, agent, source, and management state. Removal only operates on verified managed copies. External changes stop removal and require explicit handling.

## MCP model and protocol

`McpServer` is an internal model, never a file format. Adapters translate to and from each vendor format. `agentdock-mcp`:

- reads server entries from each adapter;
- preserves unrelated top-level/comment content in existing config files during edits;
- masks env/header values and suspicious argument values in lists and logs;
- uses `rmcp 3.17` in `Auto` lifecycle mode, preferring MCP `2026-07-28` and falling back to legacy initialization;
- tests stdio by resolving the command, checking cwd/env, spawning a process without a shell, connecting, listing capabilities (`tools`, `resources`, `prompts` when advertised), timing initialization, then closing;
- tests Streamable HTTP with headers/timeouts and protocol negotiation;
- never calls a tool during a connection test;
- never reports a process it did not start as "running".

## Storage schema (v1)

SQLite foreign keys enabled; migrations are forward-only. Tables: `agents`, `skills`, `skill_versions`, `skill_installations`, `mcp_servers`, `mcp_bindings`, `mcp_test_results`, `backups`, `operations`, `security_findings`, `workspaces`, `settings`, `inspection_records`. Raw secret values are not columns.

## Frontend architecture

- React 19, strict TypeScript, Vite, Tailwind CSS design tokens, Radix Dialog, Lucide icons.
- TanStack Query for IPC data and mutation invalidation; Zustand for UI-only state (theme, dialogs, command palette, task banner); React Hook Form + Zod for forms; i18next for zh-CN/en.
- Navigation: Workspace (Overview, Agents, Skills, MCP Servers, Configurations), Discover (Discover, Updates), Tools (Security, Diagnostics, Backups, Logs), bottom Settings/About.
- Window: 1280×800 default, 960×640 minimum; 220px sidebar, 48px top bar, collapsible 360px detail pane, 24px status bar.
- Every visible action calls a real backend command. Pages whose backend is not implemented show an explicit development-state panel and are not presented as working features.
- Long-running network operations show an indeterminate task banner with stage text; no fabricated percentages.

## Dependency policy

- Versions are pinned through lockfiles; Dependabot/Renovate updates are reviewed with tests.
- `unwrap`/`expect` are forbidden for recoverable paths. `any`, non-null assertions used as type suppression, disabled Strict mode, and disabled lint rules are forbidden.
- No code is copied from a competitor unless its license is compatible and attribution is recorded.
- The license of this repository is pending owner confirmation. Current candidate: Apache-2.0.

## Related documents

- [Security model](security-model.md)
- [Compatibility matrix](../adapters/compatibility-matrix.md)
- [Phase 0 research](../research/phase-0.md)
- [Task list](../development/task-list.md)
- [Roadmap](../../ROADMAP.md)
