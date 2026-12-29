# AgentDock Repository Rules

This file is the operating contract for every contributor and coding agent working in this repository.

## Product contract

- AgentDock is an open-source, local-first desktop manager for AI Agent Skills, MCP servers, configurations, and developer environments.
- One dock for all your AI agents.
- Core features must be real. Never present fixture data, mock progress, invented scan results, invented versions, or placeholder statistics as product behavior.
- A feature is "done" only after its real implementation, tests, type checks, and build verification pass.
- Core behavior is implemented in Rust crates under `crates/`. React and Tauri code compose those crates; they never reimplement install, remove, backup, or configuration mutation logic.
- Desktop and CLI share the same Rust services. Do not fork business rules between them.

## Non-negotiable safety behavior

- Never overwrite a user file without a plan, diff, explicit user confirmation, and automatic backup.
- Bind every plan to the observed file hashes and a short expiry. Re-check hashes in `execute`; abort on concurrent modification.
- Do not write into a configuration directory or skill directory that is not explicitly declared by an adapter or chosen by the user.
- Do not claim that a skill comes from a specific upstream version when the version cannot be established. Use `Unknown` or a commit/content hash.
- Never execute scripts bundled in a Skill during scan, install, detection, or update. Only the MCP connection test may start a server, and only after the user explicitly requests that test.
- Do not store tokens, API keys, passwords, or credential-bearing headers in SQLite, logs, or frontend global state. Preserve them in their existing config file or the OS keyring; redact them everywhere else.
- Static scan findings are evidence, not a guarantee of safety. Path traversal and archive integrity failures block installs.
- No automatic downloading and executing of updates.
- No account system, telemetry, or mandatory network access.

## Agent adapter rules

- Official sources and verification dates live in `docs/adapters/`.
- If a path or field is not verified, mark it `Needs verification` in docs and do not hard-code it as verified behavior.
- Keep each adapter independent. Do not force one Agent's format onto another.
- Cursor `~/.agents/skills` and Codex `~/.agents/skills` are shared by the vendors' discovery rules. AgentDock installs Codex skills there and Cursor skills into `~/.cursor/skills` so a "Cursor only" install does not silently become a Codex install.
- Do not modify project-scoped Codex configuration unless the user has selected that workspace and confirmed the plan. Codex itself ignores untrusted project config.

## Engineering rules

- TypeScript strict mode is mandatory. Do not use `any` to hide type errors.
- Rust code must not use `unwrap()` or `expect()` for recoverable runtime errors. Tests may use them.
- Error messages must name a concrete cause and, where useful, the file path and remediation.
- Use `cargo fmt`, `cargo clippy -- -D warnings`, `cargo test`, `pnpm typecheck`, `pnpm lint`, `pnpm test`, and production builds as applicable.
- All filesystem tests use temporary directories and fixtures. Tests must never read or write a developer's real Codex, Claude Code, or Cursor configuration.
- Never delete or skip a failing test to make CI pass. Fix the cause.
- Do not commit or push unless the operator explicitly asks.
- Do not publish a GitHub release or change the project license without the owner's explicit confirmation.

## Code layout

- `crates/agentdock-core`: shared models, errors, adapter trait, paths, skill metadata parsing.
- `crates/agentdock-adapters`: Codex, Claude Code, Cursor, Gemini CLI, and OpenCode adapters plus format conversion.
- `crates/agentdock-security`: path validation, safe archive extraction, static scanning rules.
- `crates/agentdock-config`: JSONC/TOML reading and minimal edits with format preservation.
- `crates/agentdock-storage`: SQLite schema, migrations, repositories, operation history.
- `crates/agentdock-backup`: backup creation/restore and file transaction engine.
- `crates/agentdock-skills`: source inspection, local library, install/remove/distribute plans and execution.
- `crates/agentdock-mcp`: MCP import/export, configuration changes, and connection diagnostics.
- `crates/agentdock-app`: Shared application facade used by both Tauri commands and the CLI; composes services and diagnostics.
- `crates/agentdock-cli`: Clap-based `agentdock` binary.
- `apps/desktop`: Tauri 2 host plus React/Vite UI.
- `docs/`: researched sources, architecture, adapter notes, security model, and task tracking.
- `tests/`: fixtures and integration tests. No real user configuration data.

## Current product name

`AgentDock` is an internal working name. Phase 0 research found multiple active projects and packages using the same name. Do not publish packages, domains, or installers under this name until the owner approves a rename or clearance. The code keeps the working name only to match this specification.

## Definition of done for a change

1. Real behavior implemented; no mock data.
2. Unit/integration coverage for failure paths, not only the happy path.
3. `cargo fmt --check`, clippy, tests, frontend typecheck/lint/tests pass.
4. Build artifacts and docs match what was actually verified.
5. Known gaps are recorded in `docs/development/task-list.md` rather than disguised as complete.
