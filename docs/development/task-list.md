# Executable task list

Legend: `[x]` implemented and verified; `[~]` partially implemented or awaiting a platform/CI verification; `[ ]` not implemented. This file is updated from real runs, never from intention.

## Phase 0 — research, architecture, environment

- [x] Inspect workspace and toolchain (Node, pnpm, Git, Python, uv, VS Build Tools, WebView2).
- [x] Install Rust stable after the default user profile install failed; verify `rustc 1.101.0` / `cargo 1.101.0`.
- [x] Read official Codex, Claude Code, Cursor, Agent Skills, and MCP specifications; record dates and links.
- [x] Record real paths, formats, scope, and capability differences in `docs/adapters/`.
- [x] Survey Skills Manager, CC Switch, MCP Inspector, MCP Shark, and same-name AgentDock projects.
- [x] Record name conflicts and release gate.
- [x] Choose dependencies and architecture boundaries.
- [x] Create repository, AGENTS.md, architecture/security docs, roadmap, this task list.

Verification: documents written; live GitHub API data captured 2026-12-27; dependency versions read from registries and lockfiles. No app runtime claim at this phase.

## Phase 1 — desktop foundation

- [x] Create Tauri 2 + React 19 + strict TypeScript + Tailwind workspace.
- [x] Configure 1280×800 / minimum 960×640 window, CSP, minimal `core:default` capability.
- [~] Sidebar/topbar/main/right detail/status layout and routes are implemented; detail panel is fixed-width rather than collapsible.
- [x] Dark/light/system tokens, zh-CN/en i18n, persisted settings (theme, language, workspace, custom paths, timeouts).
- [x] SQLite schema with versioned migration v1.
- [x] Typed IPC wrappers, unified error display, toast, dialog, task banner, command palette, Ctrl/Cmd+K and Ctrl/Cmd+F.
- [~] Operation history with redacted evidence and logs UI filters/search exists; structured tracing plus copy/export report is not implemented.
- [x] Explicit `PlannedPage` state for Updates; Discover is implemented as real GitHub repository search.
- [x] `pnpm typecheck`, `pnpm lint`, `pnpm test`, `pnpm build`, Tauri desktop release build.
- [x] Windows startup resilience: WebView2 data uses executable-adjacent `app-data\local-data`; AgentDock/CLI fall back to `app-data\agentdock` when `%APPDATA%\AgentDock` cannot be created. Verified with no environment override (window title `AgentDock`, CDP page loaded).
- [x] i18n completeness test covers all static translation keys used by UI source.

## Phase 2 — adapters and detection

- [x] `AgentAdapter` trait and Codex, Claude Code, Cursor adapters.
- [x] CLI/app/version detection with timeouts and custom absolute CLI paths.
- [x] Skill/config locations, capability flags, config validation.
- [x] Real Skill directory scanning for all adapters, including documented shared/compatibility read-only roots.
- [~] Temporary-home fixtures and unit/integration tests run on Windows; the Linux/macOS fixture matrix is configured in CI but was not run in this session.
- [x] Agents page displays live results, evidence, config paths, installation targets, and validation issues.
- [x] `AdapterEnvironment::from_process` now honors explicit `HOME`/`USERPROFILE` before OS known folders; isolated tests no longer read real user Skills/MCP configuration.

## Phase 3 — transactions and backups

- [x] Plan registry with 15-minute expiry and server-side payloads.
- [x] SHA-256 recheck and concurrent-modification rejection.
- [x] Same-directory temp writes, atomic replace where supported, read-back verify.
- [x] Automatic backup, rollback compensation, restore preview, pre-restore snapshot.
- [ ] Crash-leftover detection/reconciliation for a process killed mid-transaction.
- [x] Failure tests for conflict, DB compensation, stale plans, managed-file modification, Unicode and space paths.
- [~] Permission-denied, disk-full, and corrupt-existing-config cases are classified in code but do not each have a destructive integration fixture.
- [x] Manual config snapshot and restore verified in the AgentDock facade integration test.

## Phase 4 — Skills

- [x] Full `SKILL.md` directory parser/metadata, unknown fields preserved, executable bit preserved.
- [x] Content-addressed library; copy-based distribution (no symlink/hardlink mode).
- [x] Local folder / ZIP / public GitHub import with multi-skill discovery.
- [x] Plan/execute install, uninstall, rollback, stale plan handling.
- [x] Removal only for managed receipts; detect external modification and refuse unsafe uninstall.
- [x] Distribution from the library to additional Agents (integration test verifies code and 3 active receipts).
- [x] Real UI: list, search, sorting, selection, detail tabs (overview/SKILL.md/files/installations/security), import, distribute, remove.
- [x] Real network verification: `https://github.com/openai/skills` inspected and `define-goal` installed from commit `49f948faa9258a0c61caceaf225e179651397431` in an isolated HOME.

## Phase 5 — security scanner

- [x] Stable rule IDs and version `2026.12.1`, file/line evidence, redaction.
- [x] Path traversal, ZIP slip, symlink, entry-count/size/ratio limits.
- [x] Script/network/credential/destructive/prompt-injection rules.
- [x] Blocking critical findings and explicit limitations list.
- [x] Unit tests with benign and malicious static fixtures; tests never execute Skill content.
- [x] UI findings view with filters, summary, and redacted evidence.

## Phase 6 — MCP

- [x] Unified model and adapter conversion with unknown-field preservation.
- [x] Read existing JSON/JSONC/TOML MCP configs; import pasted config; masked preview.
- [x] Plan/execute add/update (`Upsert`) and remove via backup transaction and diff preview.
- [x] stdio test with validation, explicit action, `rmcp` Auto lifecycle, no shell.
- [x] Streamable HTTP test with headers, timeout, and TLS/network failures classified.
- [x] List tools/resources/prompts; no tool calls during tests.
- [x] Local MCP test fixtures: normal stdio, timeout, bad JSON-RPC, exit, Streamable HTTP.
- [~] Per-test process startup/graceful close is implemented; there is no persistent managed-process registry or fake "running" state.

## Phase 7 — diagnostics, workspaces, logs

- [x] Toolchain diagnostics for Git/Node/npm/npx/pnpm/Python/pip/uv/uvx/Docker/Bun/PowerShell.
- [x] No automatic installs; missing-tool hint and official install link are shown.
- [~] Copyable install commands are not implemented; only the hint/link pair is shown.
- [x] Workspace selection (Settings) and project-scoped scan scope; no whole-disk scan.
- [~] Logs have status/agent filters, search, detail drawer/panel, and error evidence; copy-redacted and report export are not implemented.
- [x] Settings, language, theme, custom paths, and timeouts persisted in SQLite.

## Phase 8 — CLI, registry, updates

- [x] CLI commands for agents/skills/mcp/doctor/backup, `--json`, `--dry-run`, explicit confirmation, and clear exit codes.
- [x] CLI and desktop share the `agentdock-app` facade and Rust services.
- [ ] Community registry JSON Schema and cache/ETag handling.
- [ ] Skill update checks and diff preview; `skills update` returns an explicit unsupported error.
- [ ] Lock file design and community export excluding credentials.

## Additional features — GitHub repository search and multi-agent tasks

- [x] GitHub repository keyword search using `/search/repositories` with best/stars/updated sorting, pagination, stars/forks/language/license/topics, and optional `GITHUB_TOKEN`.
- [x] Discover page results link to the existing GitHub Skill inspection/install flow; no repository is installed without SKILL.md inspection, security scan, and plan confirmation.
- [x] CLI `skills github-search` command and live Search API verification.
- [x] Multi-agent task service with up to 8 tasks, worker thread per task, live stdout/stderr capture, per-task status/exit code/duration, overall run status, and in-memory current-session history.
- [x] Task runner adapters: Codex (`codex exec`), Claude Code (`claude -p`), and Cursor (`cursor-agent -p`), with read-only and workspace-write permission modes.
- [x] Tasks page with goal/workspace/permission selection, editable task rows, domain-based default assignment, available-CLI status, run details, output viewer, and history.
- [x] Concurrency integration test using a barrier-based fixture (two tasks must overlap) and non-zero exit reporting.
- [~] Real Claude Code task invocation was not run against the user's account; the Claude command builder and worker/barrier path were exercised with a fixture, while Codex and cursor-agent runners were compiled only and are unavailable on this host.

## Phase 9 — release

- [~] GitHub Actions CI for Windows/macOS/Linux is configured; it has not been executed in this local session.
- [x] `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace --all-targets` (84 tests), `pnpm typecheck`, `pnpm lint`, `pnpm test` (27 tests across 8 files), `pnpm build`, Tauri build.
- [x] Chinese UI localization pass: navigation, page headings, buttons, statuses, enum labels, known adapter notes/evidence, plan/operation summaries, diagnostics hints; English resource pack remains available through Settings → Language. Live in-app switch Chinese → English → Chinese verified.
- [~] Windows NSIS installer, release CLI, and SHA-256 checksums are built locally; macOS/Linux installers are not built in this session.
- [x] Unsigned/code-signing status stated truthfully in README and artifact README.
- [x] README EN/zh-CN, CONTRIBUTING, SECURITY, Code of Conduct, CHANGELOG, issue/PR templates.
- [~] `pnpm audit --prod --audit-level high` reports no known vulnerabilities; `cargo audit` (0.23.0, 519 crate deps) reports no vulnerabilities but 2 unmaintained-dependency warnings (`chrono` RUSTSEC-2026-0543, `unsafe-libyaml` RUSTSEC-2024-0449); an automated repository secret scan is not run.
- [x] Candidate release notes and owner name/license checklist. No automatic release, tag, or push.

## Unreleased maintenance pass — 2026-12-29

- [x] Native file/folder/ZIP picker integration for Settings, Skill import, and local update comparison.
- [x] Read-only Skill copy verification: compare managed installations with the content-addressed library and an optional local candidate, including added/changed/removed file previews and explicit unsafe/missing/unverified states.
- [x] Multi-agent task hardening: process-tree tracking and kill-on-drop, single-task and run cancellation, per-task time limits, live progress summaries, clear-finished-runs, history search/status filters, and explicit workspace-write confirmation.
- [x] Bounded line-buffered CLI output with credential/control-sequence redaction before UI/history exposure.
- [x] Route-level lazy loading for desktop pages.
- [x] Quick task templates for review/tests/docs combinations.
- [x] Task run Markdown report preview, clipboard copy, and `.md` download.
- [x] Gemini CLI and OpenCode adapters with Skills, MCP config read/write/validation, shared-root discovery, and task runner commands.
- [x] Manager page + backend: OpenAI-compatible, Anthropic, and Gemini API provider selection; goal analysis into 1–8 tasks; plan review/editing; dispatch to local agents; live run monitoring; request-only API keys.
- [x] Added frontend tests for task cancellation, timeout conversion, write confirmation, history clearing, report copying, templates, and manager planning/dispatch; Rust tests for copy verification, path safety, process cleanup, output redaction, new adapters, and all three API request shapes (local mock server).
- [~] The Unreleased working-tree features are not part of the published `v0.1.0-rc.1` tag or installer yet.

## Explicit known gaps

- Product name `AgentDock` conflicts with existing GitHub projects and npm/PyPI packages; rename or clearance is a release gate. No LICENSE file is published pending owner confirmation.
- No automatic upstream updates, marketplace/registry, Skill lock file, backup encryption, or code signing. Local read-only Skill copy verification and comparison exist.
- The Updates page verifies and compares local managed copies against the content-addressed library and an optional local candidate; it does not fetch or apply upstream updates. Discover is implemented as GitHub repository keyword search.
- Multi-agent run history is in memory for the current app session; persistence is not implemented. Task cancellation, per-task time limits, and clearing finished runs are implemented.
- The task runner supports local Codex, Claude Code, cursor-agent, Gemini CLI, and OpenCode CLIs. This host only has Claude Code CLI; the other runner paths are covered by fixtures/unit tests but not live-invoked.
- No macOS/Linux native runtime verification in this session; only Windows 11 was exercised.
- Route-level lazy loading is implemented; review the latest production chunk sizes in the final build output.
- CI workflows and tag-based release automation are checked in as configuration, not as evidence of a remote run.
- Backend free-form errors/warnings and static security rule explanations remain in their source language; structured UI labels, enum values, known adapter text, plan/operation summaries, and diagnostics hints are localized.

## Current verified commands

```powershell
# Rust
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --all-targets

# Frontend
pnpm install
pnpm typecheck
pnpm lint
pnpm test
pnpm build

# Windows candidate
pnpm --filter @agentdock/desktop tauri:build -- --bundles nsis
cargo build --release -p agentdock-cli
node scripts/checksums.mjs target/release/bundle target/release/agentdock.exe
```

Local verification totals (2026-12-27, Windows 11 x64): Rust `60 passed; 0 failed`; frontend `10 passed; 0 failed`; pnpm production audit clean; NSIS installer and CLI built. See README for exact host versions and artifact paths.
