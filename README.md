# AgentDock

**One dock for all your AI agents.**

An open-source, local-first desktop manager for AI Agent Skills, MCP servers, configurations, and developer environments.

[简体中文](README.zh-CN.md)

![AgentDock Overview](docs/assets/agentdock-overview.png)

![AgentDock Skills view](docs/assets/agentdock-skills.png)

![AgentDock GitHub repository search](docs/assets/agentdock-discover.png)

![AgentDock multi-agent tasks](docs/assets/agentdock-tasks.png)

> **Status: v0.1.0 release candidate.** The initial GitHub pre-release is [v0.1.0-rc.1](https://github.com/suacfun/AgentDock/releases/tag/v0.1.0-rc.1). `AgentDock` is a working name with known naming conflicts; see [Name and release gates](#name-and-release-gates). The build is unsigned and no license file has been published yet. No account, cloud service, telemetry, or paid API is required.

## Why AgentDock

AI coding agents each use their own config files, skill folders, and MCP conventions. AgentDock gives you a single, local-first place to see what is installed, import a Skill once, distribute it to compatible agents, validate and edit MCP configuration, and understand failures.

The core differentiator is **safe change management**:

- Every mutation is a **Plan → diff/preview → Execute** transaction.
- Plans bind observed file hashes and expire after 15 minutes.
- Execute re-validates hashes, creates automatic backups, writes same-directory temp files, verifies results, and rolls back on failure.
- Installed skills are complete directories preserved in a content-addressed local library and distributed by copy to independent agent directories.
- MCP connection diagnostics explain failures (missing command, network/TLS, auth, timeout, protocol errors) instead of reporting a fake "online" state.

## Features (v0.1.0 candidate)

| Area | What is implemented |
| --- | --- |
| Agents | Codex, Claude Code, Cursor, Gemini CLI, and OpenCode adapters; CLI/desktop evidence, version probe with timeout, real config/skill locations, capability flags, custom absolute paths |
| Skills | Complete `SKILL.md` directory parsing; local folder, ZIP, and public GitHub repository/subdirectory import; multi-skill discovery; YAML frontmatter with unknown-field preservation; content hashes; copy library; read-only verification of managed copies against the library and an optional local candidate folder |
| Discover | Keyword search over public GitHub repositories (`/search/repositories`) with sorting, paging, stars/forks/license/topics, optional `GITHUB_TOKEN`; selected repos enter the same SKILL.md inspection, security scan, plan, and install flow |
| Multi-agent tasks | Split one goal into up to 8 tasks, bind each task to a domain and a local AI CLI, run them concurrently in worker threads, stream redacted stdout/stderr, set per-task time limits, stop a task or the whole run, inspect live status/duration/exit code/session history, use review/test/docs quick templates, and copy or download a Markdown run report |
| Manager | Configure an OpenAI-compatible, Anthropic, or Gemini API manager; analyze one goal into 1–8 tasks, assign available local agents by domain, review/edit the plan, dispatch it through the task runner, and monitor the run live. A request API key is not stored |
| Updates / integrity | Read-only comparison of managed Skill copies against the content-addressed library and an optional local candidate folder; per-file added/changed/removed previews; no automatic upstream fetch or application |
| Install / distribute / remove | Plan previews, conflict detection, automatic backups, rollback, cross-agent distribution from the library, managed-receipt based removal, refusal to remove externally modified skills |
| Security | Archive Zip Slip/symlink/size limits; path validation; static script rules with file/line evidence; explicit limitations; blocking for path/archive critical findings |
| MCP | Read real JSON/JSONC/TOML configs; adapter-specific conversion; pasted config preview with unknown-field retention; plan-based add/remove; stdio + Streamable HTTP tests through `rmcp 3.17`; tool/resource/prompt discovery; no tool calls during tests |
| Backups | Automatic transaction backups, manual config snapshots, restore diff preview, restore with pre-restore snapshot, delete |
| Diagnostics | Git, Node.js, npm, npx, pnpm, Python, pip, uv, uvx, Docker, Bun, PowerShell detection; no automatic installs |
| Interface | Compact desktop layout, dark/light/system themes, English/Simplified Chinese, command palette, search, toasts, dialogs, task banner, native file/folder pickers, route-level lazy loading, empty/error/loading states |
| CLI | `agentdock` binary sharing the Rust services with the desktop app |

### Explicitly not implemented in this version

- Automatic updates, account systems, telemetry, community marketplace browsing, download counts, ratings, or certification badges.
- Applying upstream Skill updates or rollback, generic symlink/hardlink distribution, native disable toggles beyond Codex's documented config format.
- Legacy standalone MCP HTTP+SSE transport, WebSocket tests, private GitHub token flows, MCP OAuth login, or tool-call testing.
- Backup encryption, code signing, or notarization.
- Persistent multi-agent run history; cancellation and time limits are implemented, but history lives in memory for the current app session and resets on restart. Tasks use each installed CLI's own login, quota, and permission rules.
- macOS/Linux runtime verification on this Windows development host (CI build/test configuration is included; no local pass is claimed).

The **Updates** page is a read-only verification and comparison tool: it checks managed Skill copies against the content-addressed library and an optional local candidate folder, showing per-file differences. It does not fetch upstream repositories or apply updates automatically. **Discover** is public GitHub repository search; selected repositories are inspected for `SKILL.md` and installed through the normal plan flow.

## Screenshot

The Overview and Skills screenshots were captured from the running v0.1.0 candidate desktop app through WebView2 on Windows, using an isolated fixture HOME (3 configured Agents, 1 installed Skill, 2 MCP servers, 1 informational security finding, 1 backup). The Discover screenshot shows a live public GitHub repository search from the running app. The Tasks screenshot shows real CLI availability on this host: Claude Code is available, while Codex and `cursor-agent` are reported as unavailable rather than simulated. All screenshots show real backend data, not hard-coded slides; no mock statistics are included.

## Local verification on this host

Run on Windows 11 x64 with Node 22.14.0, pnpm 10.23.0, Rust 1.101.0, WebView2, and MSVC Build Tools on 2026-12-27:

- `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`: pass.
- `cargo test --workspace --all-targets`: 60 tests passed (core, config, security, backup, storage, adapters, app facade, Skills, MCP, task runner, CLI/no-test crates included).
- `pnpm typecheck`, `pnpm lint`, `pnpm test`: pass; 10 Vitest tests across 5 files, including English/Simplified Chinese label parity, i18n key completeness, and localized summary/enums helpers.
- Maintenance pass on 2026-12-29: Rust `84 passed`, frontend `27 passed` across 8 Vitest files; `cargo fmt`, Clippy with `-D warnings`, strict TypeScript, and ESLint passed. These working-tree changes are not part of the `v0.1.0-rc.1` tag.
- GitHub repository search verified live through the CLI against the public Search API (query `claude skill`, sorted by stars); the running Discover page can open results and pre-fill the GitHub Skill import flow.
- Multi-agent task runner verified with an isolated fixture: two tasks reached a shared barrier concurrently, both completed, read-only permission flags were passed, and a non-zero CLI exit was reported as a failed task. The current host has Claude Code CLI but no Codex, `cursor-agent`, Gemini CLI, or OpenCode CLI; those runners show as unavailable rather than being simulated.
- Live bilingual switch verified in the running desktop app: Chinese → English via Settings → language, then back to Chinese; navigation and page titles switched correctly.
- Startup verified in the normal environment with no `AGENTDOCK_HOME` override after the data-directory fix; window title `AgentDock` and WebView2 page loaded successfully.
- `pnpm build` and `pnpm --filter @agentdock/desktop tauri:build -- --bundles nsis`: pass; NSIS installer produced.
- Real public GitHub source check and install verified against `openai/skills` at commit `49f948faa9258a0c61caceaf225e179651397431` (`define-goal`).
- Release CLI smoke in a temporary HOME: local Skill install → distribute to Claude Code/Cursor → remove Cursor copy → backup list. It found zero real MCP servers and touched no real user configuration.
- `pnpm audit --prod --audit-level high`: no known vulnerabilities found on the date above.
- `cargo audit` (cargo-audit 0.23.0, 519 crate dependencies): no known vulnerabilities; 2 unmaintained-dependency warnings (`chrono` RUSTSEC-2026-0543, `unsafe-libyaml` RUSTSEC-2024-0449).
- GitHub CI and macOS/Linux native runtime tests have not been executed in this local session.

## Download / install

The initial GitHub pre-release is [v0.1.0-rc.1](https://github.com/suacfun/AgentDock/releases/tag/v0.1.0-rc.1). It provides the Windows x64 NSIS installer, the Windows CLI, and `SHA256SUMS.txt`. The current unreleased maintenance additions (task cancellation/report/templates, copy verification, and native pickers) are not included in that tag or installer yet.

The candidate artifacts built from this tree are also kept locally:

- Release candidate folder: `artifacts/v0.1.0-candidate/` (installer, CLI, README, `SHA256SUMS.txt`)
- Windows NSIS installer: `artifacts/v0.1.0-candidate/AgentDock_0.1.0_x64-setup.exe`
- Windows CLI: `artifacts/v0.1.0-candidate/agentdock.exe`
- macOS/Linux packages: generated by Tauri when built on those platforms (see `.github/workflows/ci.yml`).

**Unsigned builds:** No code-signing certificate or Apple notarization is configured. Windows SmartScreen or macOS Gatekeeper may warn about an unsigned build. This will be stated truthfully in release notes; no signing claim is made.

Build from source:

```bash
# prerequisites: Node.js 22.14+, pnpm 10+, Rust stable (1.92+), Tauri platform prerequisites
pnpm install
pnpm typecheck
pnpm lint
pnpm test
pnpm --filter @agentdock/desktop tauri:build -- --bundles nsis   # Windows
# on macOS/Linux use the corresponding Tauri bundles
```

On Linux, install Tauri prerequisites first (WebKitGTK 4.1, GTK 3, librsvg, patchelf). On Windows, MSVC Build Tools and WebView2 Runtime are required. On macOS, install Xcode command line tools.

## Quick start

1. Start AgentDock.
2. Optionally choose a workspace directory in **Settings** (project-scoped Skills/MCP only scan that directory; the whole disk is never scanned).
3. Open **Agents** to see real detection evidence and capabilities for Codex, Claude Code, Cursor, Gemini CLI, and OpenCode.
4. Open **Skills** to import from a local folder, ZIP, or public GitHub repo. Review the candidate metadata, choose target agents and scope, then inspect the plan/diff and apply. The scan runs before planning; critical path/archive findings block installation.
5. Open **MCP Servers** to paste JSON/TOML config, inspect the masked preview, choose target agents, review the plan, then test a binding. A test only performs read-only discovery requests; it never calls a tool.
6. Open **Manager**, choose an API provider and model, describe a goal, review the generated task plan, then dispatch it to local agents and monitor the run. The API key can come from an environment variable or be entered for the request only.
7. Use **Security**, **Diagnostics**, **Backups**, and **Logs** to inspect evidence, environment health, snapshots, and operation history.

## AI Manager providers

The **Manager** page can use an API provider to analyze a goal and generate tasks for local agents. No provider credential is written to SQLite or logs.

- OpenAI-compatible: set `OPENAI_API_KEY` (optional `OPENAI_BASE_URL`; default `https://api.openai.com/v1`).
- Anthropic: set `ANTHROPIC_API_KEY` (optional `ANTHROPIC_BASE_URL`; default `https://api.anthropic.com`).
- Gemini: set `GEMINI_API_KEY` or `GOOGLE_API_KEY` (optional `GEMINI_BASE_URL`; default `https://generativelanguage.googleapis.com`).

You can also enter an API key, model, and optional base URL directly in the Manager page. The key is sent only for that planning request and is not persisted. The manager produces a reviewable plan; dispatch to local agents is explicit, and the resulting run is monitored in the same page.

### Data location and startup fallback (Windows)

Tauri/WebView2 runtime data is stored under `app-data\local-data` next to `AgentDock.exe`. AgentDock's own data defaults to `%APPDATA%\AgentDock`; if that directory cannot be created because of permissions, both the desktop app and CLI fall back to `app-data\agentdock` next to the executable. The active data directory is shown in **About**.

## CLI

```bash
agentdock agents list
agentdock agents detect
agentdock skills list
agentdock skills inspect ./my-skill
agentdock skills install ./my-skill --agent codex --yes
agentdock skills distribute my-skill --agent claude-code,cursor --yes
agentdock skills remove my-skill --agent codex --yes
agentdock skills scan ./my-skill
agentdock mcp list
agentdock mcp import ./mcp.json --agent codex --yes
agentdock mcp test my-server --agent codex
agentdock mcp inspect my-server
agentdock doctor
agentdock backup list
agentdock backup create
agentdock backup restore <backup-id> --yes
```

Global flags: `--json`, `--verbose`, `--dry-run`. Mutation commands print plans and require `--yes` in non-interactive/JSON use. Test/preview commands do not write configuration. `skills update` intentionally returns an unsupported error in this version.

## Supported agents

| Agent | Global Skills | Project Skills | MCP stdio | MCP Streamable HTTP | Notes |
| --- | --- | --- | --- | --- | --- |
| OpenAI Codex | `~/.agents/skills` | `<workspace>/.agents/skills` | Yes | Yes | User config `$CODEX_HOME/config.toml` or `~/.codex/config.toml`; project `.codex/config.toml` only when trusted |
| Claude Code | `~/.claude/skills` | `<workspace>/.claude/skills` | Yes | Yes | `CLAUDE_CONFIG_DIR` respected; user MCP in `.claude.json`; project `.mcp.json`; local scope read-only |
| Cursor | `~/.cursor/skills` | `<workspace>/.cursor/skills` | Yes | Yes | `.cursor/mcp.json`; compatibility discovery roots are read-only; Cursor-only installs do not write shared `~/.agents/skills` |
| Gemini CLI | `~/.gemini/skills` | `<workspace>/.gemini/skills` | Yes | Yes (and legacy SSE) | `~/.gemini/settings.json` and project `.gemini/settings.json`; top-level `mcpServers` with `command`, `httpUrl`, or `url`; `.agents/skills` is discovered read-only |
| OpenCode | `~/.config/opencode/skills` | `<workspace>/.opencode/skills` | Yes | Yes | `opencode.json(c)` global/project config; V2 `mcp.servers` with `local`/`remote` entries; `.claude/skills` and `.agents/skills` are discovered read-only |

Verification dates and primary sources: [docs/adapters/](docs/adapters/). Paths can change upstream; every adapter records its sources and unsupported areas.

## Safety and privacy

- Local-first by default: no account, telemetry, cloud sync, or required network.
- Network access is limited to user-requested GitHub imports, remote MCP connection tests, local agent CLIs, and optional Manager API calls.
- Skill scripts are never executed during scan, install, update, or removal.
- MCP tests start/connect only after an explicit user action and never call tools.
- Secrets are not stored in SQLite or intentionally placed in logs; MCP previews/list views mask sensitive values. Manager API keys can come from environment variables or be entered for one request; AgentDock does not persist a request key. The Manager sends the goal and planning prompt to the selected API provider.
- **Static scanning is not antivirus and cannot prove a resource is safe.** It reports rule hits with file/line evidence and explicit coverage limits.
- Backups may contain sensitive configuration; protect the local OS account and use disk encryption. Backup encryption is not implemented.

See [SECURITY.md](SECURITY.md) and [docs/architecture/security-model.md](docs/architecture/security-model.md).

## Architecture

```
React UI (apps/desktop) → Tauri commands → shared Rust services
                                            ├─ agentdock-core / adapters
                                            ├─ agentdock-skills / security / config
                                            ├─ agentdock-mcp
                                            └─ agentdock-backup / storage
agentdock CLI ───────────────────────────────────────┘
```

- Core business rules live in Rust crates; React/Tauri do not reimplement install, removal, backup, or config mutation logic.
- SQLite stores metadata, receipts, scan findings, settings, and operation history only.
- Pending plans stay server-side with their payloads; the UI receives previews.
- Tauri uses `core:default` capability only — no shell, filesystem, HTTP, or process plugin.
- See [docs/architecture/overview.md](docs/architecture/overview.md).

## Development

```bash
# Frontend
pnpm install
pnpm typecheck
pnpm lint
pnpm test
pnpm build

# Rust workspace
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --all-targets

# Desktop dev
pnpm dev
```

- [Task list and verification status](docs/development/task-list.md)
- [Phase 0 research](docs/research/phase-0.md)
- [Roadmap](ROADMAP.md)
- [Contributing](CONTRIBUTING.md)
- [Code of Conduct](CODE_OF_CONDUCT.md)

## Name and release gates

`AgentDock` is **not a clear public name**. On 2026-12-27, GitHub already had multiple repositories named AgentDock, including active `uvwt/agentdock` and `AgentDock/AgentDock`; npm and PyPI also have `agentdock` packages. The owner explicitly requested this initial GitHub pre-release and Windows installer under the working name. Renaming or clearance remains a gate before publishing package names, domains, or later releases under the same name.

License: proposed **Apache-2.0**, pending explicit owner confirmation. No `LICENSE` file is published yet. Do not treat dependency licenses or this README as a final license grant.

Release checklist and known limitations are tracked in [docs/development/task-list.md](docs/development/task-list.md).
