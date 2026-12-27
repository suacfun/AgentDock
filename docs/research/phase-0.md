# Phase 0 research record

- Research date: 2026-12-27 (Asia/Shanghai)
- Scope: environment, official Codex / Claude Code / Cursor Skills and MCP behavior, Agent Skills specification, MCP protocol, competitors, name clearance, dependency selection.
- Source policy: primary vendor documentation or live GitHub API data. Every path used by an adapter is linked from `docs/adapters/`.

## 1. Development environment

| Tool | Detected value | Status |
| --- | --- | --- |
| OS | Windows 11 Pro, build 10.0.26200 | Ready |
| Rust | rustc 1.101.0, cargo 1.101.0, stable-x86_64-pc-windows-msvc | Installed in an isolated workspace toolchain because `%USERPROFILE%\.cargo\bin` rejected rustup writes |
| Node.js | v22.14.0 | Ready |
| pnpm | 10.23.0 | Ready |
| Git | 2.52.0.windows.1 | Ready |
| Python | 3.10.0 (`py` also exposes 3.14.0) | Ready |
| uv | 0.13.7 | Ready |
| MSVC C++ Build Tools | Detected | Detected with vswhere |
| WebView2 Runtime | 159.0.4402.78 | Ready |
| Tauri CLI | not installed globally | Will be a workspace devDependency |
| WSL | not assessed | Remains a separate environment; never merged with native Windows detection |

The isolated Rust toolchain used for verification lives in an external tools directory outside the repository and is not part of a user install. Contributors with a normal Rust installation only need `cargo` on `PATH`.

Reproduction checks:

```powershell
Get-Command node,pnpm,git,python,uv
rustc --version
cargo --version
pnpm --version
```

On the verification machine the rustup installer first failed with access denied under the user profile; installing to an isolated `CARGO_HOME`/`RUSTUP_HOME` with `--no-modify-path` succeeded. This is an environment workaround, not a product requirement.

## 2. Official Skills behavior

### Codex

Primary sources: [Build skills](https://learn.chatgpt.com/docs/build-skills.md) and [Configuration Reference](https://learn.chatgpt.com/docs/config-file/config-reference.md), both read on 2026-12-27.

- A skill is a directory with `SKILL.md`; optional `scripts/`, `references/`, `assets/`, and `agents/openai.yaml`.
- `SKILL.md` frontmatter must include `name` and `description`.
- User skills: `$HOME/.agents/skills`.
- Repository skills: `.agents/skills` in the working directory and enclosing repository directories up to the repository root.
- Admin skills: `/etc/codex/skills`; bundled system skills ship with Codex.
- Codex follows symlinked skill folders.
- Disabling without deletion is documented: `[[skills.config]]` with an absolute `path` or a `name` and `enabled = false`, stored in `~/.codex/config.toml`.
- Configuration: user `~/.codex/config.toml`; project `.codex/config.toml` is loaded only for trusted projects. `$CODEX_HOME` relocates the user configuration home.
- MCP entries live under `[mcp_servers.<id>]`; stdio uses `command`, `args`, `env`, `cwd`; Streamable HTTP uses `url`, `http_headers`, `bearer_token_env_var`; `enabled` can disable an entry without deleting it.

AgentDock decision: install Codex skills to `$HOME/.agents/skills/<name>` (global) and `<workspace>/.agents/skills/<name>` (project). Disable using the documented `[[skills.config]]` entry, never a made-up field.

### Claude Code

Primary sources: [Extend Claude with skills](https://code.claude.com/docs/en/skills.md), [Connect Claude Code to tools via MCP](https://code.claude.com/docs/en/mcp.md), [Settings](https://code.claude.com/docs/en/settings.md), and [Explore the .claude directory](https://code.claude.com/docs/en/claude-directory.md), all read on 2026-12-27.

- Personal skills: `~/.claude/skills/<skill-name>/SKILL.md`.
- Project skills: `.claude/skills/<skill-name>/SKILL.md`; project-root and nested directories are recognized by Claude Code. Nested discovery is more involved and is not required for a first install target.
- Claude Code also has plugin, enterprise, additional-directory, and claude.ai-synced sources. AgentDock only writes the personal and root project locations; it never edits synced or plugin skills.
- `CLAUDE_CONFIG_DIR` moves personal settings, history, plugins, and `.claude.json`; default is `~/.claude` and `~/.claude.json`.
- `SKILL.md` uses the Agent Skills frontmatter; Claude Code adds fields such as `disable-model-invocation`, `user-invocable`, `context`, `agent`, `allowed-tools`, and `paths`. Unknown fields must be preserved.
- MCP scopes: local (`~/.claude.json` under the current project entry), project (`.mcp.json` at project root), user (`~/.claude.json` top level). Precedence is local → project → user → plugin → connectors.
- A remote entry with `url` but no `type` is an error. HTTP must write `"type": "http"` (or `"streamable-http"` as an accepted alias). Plugin-provided/local `env` supports `${VAR}` expansion.
- Skills can be disabled natively through `skillOverrides` in settings; the `/skills` menu writes that to `.claude/settings.local.json`. AgentDock does not yet implement this toggle.

AgentDock decision: user-scope MCP server changes edit top-level `mcpServers` in `<config-dir>/.claude.json`; project-scope changes edit `<workspace>/.mcp.json`. Do not rewrite unrelated project state in `~/.claude.json`.

### Cursor (official docs redirect)

`cursor.com/docs/skills.md` and `cursor.com/docs/mcp.md` currently redirect (HTTP 308) to the official pages [Agent skills](https://docs.grok.com/build/agents-window/skills.md) and [MCP](https://docs.grok.com/build/agents-window/mcp.md). Both were read on 2026-12-27. The pages cover the "Agents Window" and distinguish its behavior from the Terminal UI.

- User skill locations for the Agents Window: `~/.agents/skills/` and `~/.cursor/skills/`.
- Project skill locations: `.agents/skills/` and `.cursor/skills/`.
- `~/.agents/skills/` is shared with Codex. To keep an AgentDock "Cursor-only" operation isolated, Cursor installs go to `~/.cursor/skills/` or `<workspace>/.cursor/skills/`.
- Cursor recursively finds `SKILL.md` below its skill roots. `name` must match the containing folder per its frontmatter table.
- MCP: global `~/.cursor/mcp.json`, project `.cursor/mcp.json`; JSON root has `mcpServers`. STDIO uses `command`, `args`, `env`, optional `envFile`; remote uses `url` and `headers`. Variable interpolation includes `${env:NAME}`, `${workspaceFolder}`, `${userHome}`.
- The Terminal UI has an additional Grok-style `[mcp_servers]` / `.grok` surface. It is not implemented by AgentDock 0.1 and must not be mixed into Cursor's `.cursor` files.

AgentDock decision: write Cursor skills and MCP configuration only to `.cursor` locations. Do not write to `.agents` on Cursor's behalf because that also changes Codex's view.

### Agent Skills open standard

Source: [Agent Skills specification](https://agentskills.io/specification), read on 2026-12-27.

- Required: `name` (1–64 chars, lowercase letters/digits/hyphens, no leading/trailing or consecutive hyphens) and `description` (non-empty, ≤1024 chars).
- Optional standard fields: `license`, `compatibility` (≤500 chars), `metadata` (string map), `allowed-tools` (space-separated pre-approved tools).
- Unknown fields must be preserved because agent-specific extensions exist.
- Version is not a required standard field. AgentDock reports a declared version when present, otherwise a Git tag/commit or content hash, otherwise `Unknown`.

## 3. MCP protocol status

Sources: [MCP 2026-07-28 overview](https://modelcontextprotocol.io/specification/2026-07-28/basic/transports.md), [versioning](https://modelcontextprotocol.io/specification/2026-07-28/basic/versioning.md), and the [official Rust SDK README](https://github.com/modelcontextprotocol/rust-sdk), read on 2026-12-27.

- Stable revision: `2026-07-28`. Modern clients send version/identity/capability metadata per request and use `server/discover`; legacy clients use the `initialize` handshake. Dual-era servers coexist.
- Stdio remains newline-delimited JSON-RPC; Streamable HTTP uses POST plus JSON or request-scoped SSE.
- Official Rust SDK `rmcp` 3.17.0 implements `2026-07-28` and remains compatible with `2025-11-25` and earlier. It intentionally omits the deprecated standalone 2024-11-05 HTTP+SSE transport.
- AgentDock uses `rmcp` in Auto lifecycle mode (prefer `2026-07-28`, fall back to legacy initialization). We do not claim standalone legacy SSE support in 0.1.

## 4. Competitor survey (live GitHub API, 2026-12-27)

| Project | Signal | License | Relevant capability | Evidence of unsolved needs |
| --- | --- | --- | --- | --- |
| [xingkongliang/skills-manager](https://github.com/xingkongliang/skills-manager) | 8,277 stars, 205 open issues, active 2026-12-25 | MIT | Desktop library/sync for skills across many agents, marketplace, backup | Open issues include black-screen previews (#144, #69), launch failures (#111, #412), request for CLI/MCP automation (#90) |
| [jiweiyeah/Skills-Manager](https://github.com/jiweiyeah/Skills-Manager) | 1,081 stars, 36 open issues, pushed 2026-09-10 | MIT | Tauri 2 + React 19, symlink sync to 32 tools, per-tool enable, marketplace | Imported skill disappears (#20), install failures (#29), repair causes skills to vanish (#23), explicit request for copy-based sync (#6) |
| [farion1231/cc-switch](https://github.com/farion1231/cc-switch) | 164,295 stars, 799 open issues, active 2026-12-26 | MIT | Provider switching plus MCP/Skills/Prompts for many agents | WSL and native configs at once (#4043), CLI tool coverage tracker (#1855),, Codex schema mismatch (#7459), GUI/CLI gap (#2334) |
| [modelcontextprotocol/inspector](https://github.com/modelcontextprotocol/inspector) | 11,569 stars, 19 open issues, active 2026-12-26 | GitHub reports NOASSERTION | Reference MCP web/CLI/TUI testing, protocol discovery, tool calls | Not a local config manager; secrets handling is a documented constraint; configuration and backup workflow are out of scope |
| [mcp-shark/mcp-shark](https://github.com/mcp-shark/mcp-shark) | 182 stars, active 2026-04-26 | README states Non-Commercial; GitHub reports NOASSERTION | MCP config scanning, traffic capture, security analysis | License blocks copying code into an Apache-2.0 project; scope is inspection, not safe install/rollback |
| [uvwt/agentdock](https://github.com/uvwt/agentdock) | 1,317 stars, active 2026-12-21 | Apache-2.0 | Secure MCP runtime/remote machine control, not a Skills desktop manager | Same name; adjacent MCP category |
| [AgentDock/AgentDock](https://github.com/AgentDock/AgentDock) | 1,790 stars, active 2026-07-14 | MIT | Agent-building framework and hosted hub | Same name and overlapping agent/MCP/skills topics |

Observed gap: the closest products are strong at catalog/library and one-click sync, but public issues repeatedly show installation, preview, repair, and recovery failures. AgentDock's differentiator should be **safe transactions with visible diffs, backups and rollback**, plus a **diagnostic MCP doctor** and **cross-agent distribution** without forcing symlinks. We will not copy code from non-compatible licenses; no competitor code was reused in this repository.

## 5. Name conflict — release gate

`AgentDock` is not a clear name. Live evidence on 2026-12-27:

- Multiple GitHub repositories named AgentDock, including active `uvwt/agentdock` (1,317 stars) and `AgentDock/AgentDock` (1,790 stars).
- npm package `agentdock` exists (latest 0.0.40, terminal AI agent remote console).
- PyPI package `agentdock` exists (0.4.0).
- `agdc.dev` markets an "AgentDock — the desktop app for your coding agents".

Decision: keep `AgentDock` as the working name inside this repository as requested, but treat a rename or explicit legal clearance as a release blocker before creating public package names, a domain, or installers. This is not legal advice. No claim of trademark clearance is made.

## 6. Dependency selection

Rust versions were read from crates.io, npm versions from the npm registry, on 2026-12-27. Serde/YAML parse versions and Tauri versions are pinned in `Cargo.toml`/`Cargo.lock`; frontend versions are pinned through `pnpm-lock.yaml`.

Key Rust choices:

| Crate | Version | License | Why |
| --- | --- | --- | --- |
| tauri / tauri-build | 2.13.1 / 2.8.1 | Apache-2.0 OR MIT | Required desktop runtime |
| tokio | 1.55.0 | MIT | Async runtime shared by MCP and tasks |
| serde / serde_json | 1.0.230 / 1.0.157 | MIT OR Apache-2.0 | IPC and storage |
| rusqlite | 0.44.0 (bundled) | MIT | Local SQLite without requiring a system SQLite install |
| toml_edit | 0.25.22 | MIT OR Apache-2.0 | Comment/format-preserving TOML edits |
| jsonc-parser | 0.34.2 | MIT | Parse JSON/JSONC; CST-based edits where feasible |
| reqwest | 0.13.5 | MIT OR Apache-2.0 | GitHub and HTTP MCP requests |
| rmcp | 3.17.0 | Apache-2.0 | Official MCP SDK, current protocol and legacy compatibility |
| zip | 9.10.1 | MIT | Archive inspection; custom safe extraction on top |
| tempfile | 3.27.0 | MIT OR Apache-2.0 | Same-directory temporary files and atomic persistence |
| thiserror | 2.0.24 | MIT OR Apache-2.0 | Typed errors |
| sha2 | 0.11.3 | MIT OR Apache-2.0 | Content integrity |
| clap | 4.6.10 | MIT OR Apache-2.0 | CLI |
| regex | 1.12.x | MIT OR Apache-2.0 | Static security rules |

Frontend choices: React 19.3.1, Vite 8.4.6, Tailwind CSS 4.3.5, Radix UI Dialog 1.3.8, Lucide 1.96, Zustand 5.1.1, TanStack Query 5.108, TanStack Table 8.21.3 (v8 API for the stable table primitives used here), React Hook Form 7.94, Zod 4.6.7, i18next 27.2, React Router 7.18, Vitest 5.1.2, Testing Library 16.3, jsdom 28.1.0. TypeScript is pinned to 5.9.3 for compatibility with `typescript-eslint` 8.77; ESLint is 9.39.5. jsdom is pinned below 30 because jsdom 30/31 and their undici 8 dependency require Node 22.22+ while this host has Node 22.14; jsdom 28.1.0 works with Vitest 5.1.2 on this Node version. No `any` is allowed. Exact installed versions are in the lockfiles.

Rejected for 0.1: `mcp-shark` and `MCP Inspector` code (non-compatible/unclear license for direct reuse), any client-side telemetry, any paid service dependency, any globally installed CLI dependency.

## 7. Decisions and open risks

1. AgentDock will use copy-based skill distribution by default. Symlinks/hardlinks are deliberately deferred; this avoids the failures seen in existing sync tools and keeps Windows behavior predictable.
2. Every mutation is plan + execute with expired plans, hash re-check, automatic backup, and rollback.
3. We use `rmcp` rather than hand-writing JSON-RPC. Legacy HTTP+SSE is out of scope for 0.1 and will be reported as unsupported.
4. Name collision is a blocking release risk (Section 5).
5. Desktop E2E on macOS/Linux cannot be executed on this Windows host. CI must build/test those targets; no local cross-platform claim is made.
6. Code signing and notarization are not configured. Release notes must state that unsigned builds may trigger OS warnings.
7. Tests never access real user Codex/Claude/Cursor directories. A `HOME`/environment override is injected for fixtures.
8. The official Cursor docs are currently redirected to `docs.grok.com` and describe both Agents Window and Terminal UI. AgentDock 0.1 targets only paths that the official page still maps to Cursor (`.cursor` and user `.cursor`). Any new `grok` paths require a separate verification pass.
