# Adapter compatibility matrix

Verified: 2026-12-29. Sources and exact evidence per adapter are in [codex.md](codex.md), [claude-code.md](claude-code.md), [cursor.md](cursor.md), [gemini-cli.md](gemini-cli.md), and [opencode.md](opencode.md).

| Capability | Codex | Claude Code | Cursor (Agents Window / `.cursor`) | Gemini CLI | OpenCode |
| --- | --- | --- | --- | --- | --- |
| Detected CLI / app | `codex` on PATH, custom CLI path | `claude` on PATH, custom CLI path | `cursor`/`cursor-agent` on PATH plus known app paths; directory existence alone is not installation proof | `gemini` on PATH, custom CLI path | `opencode` on PATH, custom CLI path |
| User config | `$CODEX_HOME/config.toml` or `~/.codex/config.toml` | `$CLAUDE_CONFIG_DIR/settings.json` or `~/.claude/settings.json`; MCP user file follows `CLAUDE_CONFIG_DIR/.claude.json` | `~/.cursor/mcp.json` | `~/.gemini/settings.json` | `~/.config/opencode/opencode.json(c)` |
| Project config | `<workspace>/.codex/config.toml` (trusted project) | `<workspace>/.mcp.json` (MCP); `.claude/settings*.json` | `<workspace>/.cursor/mcp.json` | `<workspace>/.gemini/settings.json` | `<workspace>/.opencode/opencode.json(c)` or direct `opencode.json(c)` |
| Global skills target | `~/.agents/skills` | `~/.claude/skills` | `~/.cursor/skills` | `~/.gemini/skills` | `~/.config/opencode/skills` |
| Project skills target | `<workspace>/.agents/skills` | `<workspace>/.claude/skills` | `<workspace>/.cursor/skills` | `<workspace>/.gemini/skills` | `<workspace>/.opencode/skills` |
| Additional read-only skill locations | none needed for 0.1 | plugin, enterprise, additional dirs, synced (not managed) | user/project `.agents/skills`, Claude/Codex compatibility dirs (reported but not written by Cursor adapter) | user/project `.agents/skills` alias | user/project `.claude/skills` and `.agents/skills` compatibility dirs |
| Global skill support | Yes | Yes | Yes | Yes | Yes |
| Project skill support | Yes | Yes | Yes | Yes | Yes |
| MCP stdio | Yes | Yes | Yes | Yes | Yes |
| MCP Streamable HTTP | Yes | Yes | Yes | Yes (`httpUrl`) | Yes (`type: remote`) |
| Legacy standalone SSE | Not exposed by Codex config | Deprecated; configured via `type: sse`; not implemented in AgentDock 0.1 | Legacy docs show SSE via URL; AgentDock 0.1 tests Streamable HTTP only | Yes via `url` in settings; adapter reads/writes it | Not in the V2 config shape |
| Native skill disable | `[[skills.config]] path/name + enabled=false` | `skillOverrides` in settings | `disable-model-invocation` is skill-authored; no AgentDock toggle yet | CLI `/skills disable` state; not managed by adapter | No AgentDock toggle |
| Configuration editing | TOML via `toml_edit` | JSON / JSONC | JSON / JSONC | JSON/JSONC via `jsonc_set` | JSON/JSONC via `jsonc_set` |
| MCP config shape | `[mcp_servers.<name>]` | JSON `mcpServers` (user/local in `.claude.json`; project `.mcp.json`) | JSON `mcpServers` | Top-level `mcpServers`; `command`, `httpUrl`, or `url` | V2 `mcp.servers` with `type: local/remote` |
| MCP HTTP auth header support | `http_headers` or env-based `bearer_token_env_var` | `headers` with `${VAR}` expansion | `headers` with `${env:NAME}` expansion | `headers` | `headers` |
| MCP enabled flag | `enabled=false` documented | No per-entry enabled flag; `disabledMcpServers` project state / approvals | No documented per-entry flag in `mcp.json` | Separate `mcp-server-enablement.json`; adapter does not write | `disabled=true` |
| Plugin skills | Yes (OpenAI plugins) | Yes | Plugin/marketplace | Extensions | Plugins |
| AgentDock install behavior | Copy into target root | Copy into target root | Copy into target root | Copy into `.gemini`/project target | Copy into `.opencode`/project target |
| AgentDock unsupported | Plugin management, admin/system skills | Plugin/synced/enterprise/extra-dir management | Terminal UI `.grok` paths/plugins/cloud sync | Extension management, enablement state, local scope | Multiple-config merge while editing, V1 layout, plugin management |

## Capability declarations in code

Each adapter returns an `AgentCapabilities` value. The presence of a config directory does not enable capabilities. Capability flags are compiled from verified adapter behavior and shown in the UI. A capability must not be advertised until the corresponding code path and test exist.

## Shared skills roots

- Codex and Cursor Agents Window read `~/.agents/skills`. AgentDock assigns that root to Codex and uses `~/.cursor/skills` for Cursor-only installs. Cursor discovery still reports skills found there as visible.
- Gemini CLI also reads `~/.agents/skills` as an alias, and OpenCode reads both `.agents/skills` and `.claude/skills` as compatibility roots. AgentDock installs to each vendor-specific root and reports those shared roots as read-only.

## Verification status

| Item | Status | Note |
| --- | --- | --- |
| Codex config/skills paths | Verified from official docs | 2026-12-27 |
| Claude Code config/skills/MCP scopes | Verified from official docs | 2026-12-27 |
| Cursor `.cursor` skill/MCP paths | Verified from official redirected docs | 2026-12-27 |
| Gemini CLI skills/MCP paths | Verified from official docs | 2026-12-29 |
| OpenCode skills/config/MCP paths | Verified from official docs | 2026-12-29 |
| Cursor executable install locations on Windows/macOS/Linux | Heuristic, needs same-version installation test | Not treated as proof by itself |
| Gemini CLI and OpenCode live CLI invocation | Not verified on this host | Executables are absent; command builders and adapter tests are implemented |
| Cursor Terminal UI `.grok` paths | Not implemented | Requires separate verification |
| MCP standalone legacy SSE | Partially implemented | Gemini legacy SSE is mapped; other adapters keep existing limits |
