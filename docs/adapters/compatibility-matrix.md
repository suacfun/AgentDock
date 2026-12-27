# Adapter compatibility matrix

Verified: 2026-12-27. Sources and exact evidence per adapter are in [codex.md](codex.md), [claude-code.md](claude-code.md), and [cursor.md](cursor.md).

| Capability | Codex | Claude Code | Cursor (Agents Window / `.cursor`) |
| --- | --- | --- | --- |
| Detected CLI / app | `codex` on PATH, custom CLI path | `claude` on PATH, custom CLI path | `cursor`/`cursor-agent` on PATH plus known app paths; directory existence alone is not installation proof |
| User config | `$CODEX_HOME/config.toml` or `~/.codex/config.toml` | `$CLAUDE_CONFIG_DIR/settings.json` or `~/.claude/settings.json`; MCP user file follows `CLAUDE_CONFIG_DIR/.claude.json` | `~/.cursor/mcp.json` |
| Project config | `<workspace>/.codex/config.toml` (trusted project) | `<workspace>/.mcp.json` (MCP); `.claude/settings*.json` | `<workspace>/.cursor/mcp.json` |
| Global skills target | `~/.agents/skills` | `~/.claude/skills` | `~/.cursor/skills` |
| Project skills target | `<workspace>/.agents/skills` | `<workspace>/.claude/skills` | `<workspace>/.cursor/skills` |
| Additional read-only skill locations | none needed for 0.1 | plugin, enterprise, additional dirs, synced (not managed) | user/project `.agents/skills`, Claude/Codex compatibility dirs (reported but not written by Cursor adapter) |
| Global skill support | Yes | Yes | Yes |
| Project skill support | Yes | Yes | Yes |
| MCP stdio | Yes | Yes | Yes |
| MCP Streamable HTTP | Yes | Yes | Yes |
| Legacy standalone SSE | Not exposed by Codex config | Deprecated; configured via `type: sse`; not implemented in AgentDock 0.1 | Legacy docs show SSE via URL; AgentDock 0.1 tests Streamable HTTP only |
| Native skill disable | `[[skills.config]] path/name + enabled=false` | `skillOverrides` in settings | `disable-model-invocation` is skill-authored; no AgentDock toggle yet |
| Configuration editing | TOML via `toml_edit` | JSON / JSONC | JSON / JSONC |
| MCP config shape | `[mcp_servers.<name>]` | JSON `mcpServers` (user/local in `.claude.json`; project `.mcp.json`) | JSON `mcpServers` |
| MCP HTTP auth header support | `http_headers` or env-based `bearer_token_env_var` | `headers` with `${VAR}` expansion | `headers` with `${env:NAME}` expansion |
| MCP enabled flag | `enabled=false` documented | No per-entry enabled flag; `disabledMcpServers` project state / approvals | No documented per-entry flag in `mcp.json` |
| Plugin skills | Yes (OpenAI plugins) | Yes | Plugin/marketplace |
| AgentDock 0.1 install behavior | Copy into target root | Copy into target root | Copy into target root |
| AgentDock 0.1 unsupported | Plugin management, admin/system skills | Plugin/synced/enterprise/extra-dir management | Terminal UI `.grok` paths/plugins/cloud sync |

## Capability declarations in code

Each adapter returns an `AgentCapabilities` value. The presence of a config directory does not enable capabilities. Capability flags are compiled from verified adapter behavior and shown in the UI. A capability must not be advertised until the corresponding code path and test exist.

## Shared `~/.agents/skills`

Both Codex and the current Cursor Agents Window read user skills from `~/.agents/skills`. AgentDock intentionally assigns that root to Codex and uses `~/.cursor/skills` for Cursor-only installs. Cursor discovery still reports skills found in `~/.agents/skills` as visible to Cursor, with a note that AgentDock does not own the files there unless a Codex installation receipt exists.

## Verification status

| Item | Status | Note |
| --- | --- | --- |
| Codex config/skills paths | Verified from official docs | 2026-12-27 |
| Claude Code config/skills/MCP scopes | Verified from official docs | 2026-12-27 |
| Cursor `.cursor` skill/MCP paths | Verified from official redirected docs | 2026-12-27 |
| Cursor executable install locations on Windows/macOS/Linux | Heuristic, needs same-version installation test | Not treated as proof by itself |
| Cursor Terminal UI `.grok` paths | Not implemented | Requires separate verification |
| MCP standalone legacy SSE | Not implemented | MCP 2026-07-28 removed standalone HTTP+SSE from the current transport set; rmcp omits it |
