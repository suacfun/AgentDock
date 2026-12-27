# Changelog

All notable changes to AgentDock are documented here. Versions follow Semantic Versioning once a public release exists. Dates use the project's development timezone (Asia/Shanghai) unless noted.

## [Unreleased candidate] — 0.1.0

This is a development candidate, not a published release. The project name and license require owner confirmation before release.

### Added

- Tauri 2 desktop app + React 19 + strict TypeScript UI with a compact 1280×800 layout, light/dark/system themes, and English/Simplified Chinese resources.
- Chinese UI localization pass covering navigation, page headings, buttons, statuses, enum labels, known adapter notes/evidence, diagnostics hints, and generated plan/operation summaries; the English resource pack is preserved and live language switching was verified in the running app.
- Codex, Claude Code, and Cursor adapters with official source notes, real CLI/app evidence, capability declarations, skill/config discovery, and custom path support.
- Local-first SQLite storage with versioned migrations for agents, skills/versions/installations, workspaces, operations, security scans/findings, backups, settings, and MCP test results.
- Skill source inspection for local folders, ZIP archives, and public GitHub repositories/subdirectories; multi-skill discovery and metadata parsing with unknown-field preservation.
- Content-addressed Skill library and copy-based distribution to multiple agents, including distributing an already imported library copy.
- Discover page: keyword search over public GitHub repositories with sort, pagination, stars/forks/language/license/topics, optional `GITHUB_TOKEN`, and one-click handoff to the Skill inspection/install flow.
- Multi-agent Tasks page: assign up to 8 tasks to Codex, Claude Code, or `cursor-agent`, choose read-only or workspace-write permission, run tasks concurrently in worker threads, stream stdout/stderr, and inspect per-task status, duration, exit code, and current-session history.
- Plan → preview/diff → execute workflow with 15-minute expiry, SHA-256 checks, automatic backups, same-directory temp files, atomic replacement where supported, read-back verification, and rollback.
- Static security scanner with stable rules, severities, evidence, line numbers, archive/path protections, and explicit limitations.
- Windows startup resilience: WebView2 runtime directories use an executable-adjacent `app-data` override, and AgentDock/CLI fall back to `app-data\agentdock` when the default `%APPDATA%\AgentDock` cannot be created.
- MCP import from JSON/JSONC/TOML with masked previews and unknown-field preservation; per-agent config adapters; plan-based add/remove.
- MCP connection tests through `rmcp 3.17` (Auto lifecycle: prefer `2026-07-28`, fall back to legacy initialization) for stdio and Streamable HTTP, with tool/resource/prompt discovery and no tool invocation.
- Backup listing, manual config snapshots, restore previews, restore, and delete.
- Environment diagnostics for Git, Node.js, npm, npx, pnpm, Python, pip, uv, uvx, Docker, Bun, and PowerShell.
- Independent `agentdock` CLI sharing the same Rust services; `--json`, dry-run/plans, confirmation, exit codes.
- Operation history, toasts, confirmation and plan dialogs, command palette, keyboard shortcuts, and an explicit task banner.
- Windows NSIS installer built locally (unsigned), release CLI, SHA-256 checksums, CI workflows, community templates, and documentation.

### Explicitly not implemented in 0.1

- Automatic updates, account systems, telemetry, and paid API dependencies.
- Skill update checking/diff/rollback and native disable toggles beyond Codex's documented option (parser only, no UI toggle).
- Community registry browsing and lock files.
- Legacy standalone MCP HTTP+SSE transport.
- Private GitHub credential flow and OAuth for remote MCP.
- Symlink/hardlink Skill distribution strategies.
- Backup encryption and code signing.
- Persistent or cancellable multi-agent task runs; history is held in memory for the current app session.

### Verification

On Windows 11 x64 on 2026-12-27: Rust workspace `60 passed; 0 failed`; frontend `10 passed; 0 failed`; `cargo fmt --check`, Clippy with `-D warnings`, strict TypeScript, ESLint, Vite build, and Tauri NSIS build passed. The release CLI completed install → distribute → remove in an isolated HOME. `pnpm audit --prod --audit-level high` reported no known vulnerabilities; `cargo audit` reported no vulnerabilities but two unmaintained-dependency warnings (`chrono`, `unsafe-libyaml`). GitHub CI, macOS/Linux native execution, and any signing claim remain unverified here.

Full details and known gaps are recorded in [docs/development/task-list.md](docs/development/task-list.md). Do not treat this changelog as proof of a published artifact.
