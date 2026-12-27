# Cursor adapter notes

Verified: 2026-12-27.

## Official sources and redirects

- `https://cursor.com/docs/skills.md` returns HTTP 308 → [Agent skills](https://docs.grok.com/build/agents-window/skills.md).
- `https://cursor.com/docs/mcp.md` returns HTTP 308 → [MCP](https://docs.grok.com/build/agents-window/mcp.md).
- The redirected pages describe the "Agents Window" and a separate Terminal UI. AgentDock 0.1 implements the Agents Window/Cursor editor paths only.
- See also [Customize Cursor](https://docs.grok.com/build/agents-window/customize-cursor.md) for surface/home-folder distinctions referenced by the skills page.

## Paths used by AgentDock

| Purpose | Default | Override |
| --- | --- | --- |
| CLI lookup | `cursor`, then `cursor-agent`, on `PATH` | AgentDock custom CLI path |
| Desktop app evidence (heuristic) | Windows `%LOCALAPPDATA%\Programs\cursor\Cursor.exe`, `%ProgramFiles%\Cursor\Cursor.exe`; macOS `/Applications/Cursor.app`; Linux common per-user install dirs | Treated as auxiliary evidence, never the only reason to claim installed |
| Global config root | `~/.cursor` | AgentDock custom config root |
| Global MCP file | `~/.cursor/mcp.json` | Custom config root + `mcp.json` |
| Project MCP file | `<workspace>/.cursor/mcp.json` | Workspace selected by user |
| Global skills target | `~/.cursor/skills` | AgentDock custom skills root |
| Project skills target | `<workspace>/.cursor/skills` | Workspace selected by user |
| Cursor-readable Codex/Claude dirs | `~/.agents/skills`, `~/.codex/skills`, `~/.claude/skills`, and project equivalents | Reported as compatibility/discovery locations, not install targets |

`~/.agents/skills` is shared with Codex. The Cursor adapter's **install** root for user scope is `~/.cursor/skills` so selecting Cursor alone does not silently install into Codex. Scans may show additional read-only roots for visibility; those roots are labeled shared/read-only.

The CLI executable name varies across Cursor releases/surfaces. Detection tries known names and reports the evidence. A custom CLI path is supported. If only a config directory exists, the status is `ConfigOnly`, not installed.

## Skills format

Cursor requires `name` and `description`; `name` must match the parent folder. Optional standard fields plus `paths`, `disable-model-invocation`, `icon`, `color`, `metadata`. Unknown fields are preserved. `globs` is a legacy fallback and is retained.

## MCP shape

Global `~/.cursor/mcp.json` and project `.cursor/mcp.json`:

```json
{
  "mcpServers": {
    "local": {
      "command": "npx",
      "args": ["-y", "example-mcp-server"],
      "env": { "API_KEY": "${env:API_KEY}" }
    },
    "remote": {
      "url": "https://example.com/mcp",
      "headers": { "Authorization": "Bearer ${env:MCP_TOKEN}" }
    }
  }
}
```

- stdio requires `type: "stdio"` according to the docs' field table; the doc example omits it. AgentDock writes `type: "stdio"` to satisfy the documented requirement.
- Remote entries use `url` (and optional `headers`). AgentDock does not force a `type` field for remote entries because the official example omits it.
- Existing static auth/oauth/envFile fields and unknown keys are preserved unless the user edits that field.
- Variable interpolation syntax for Cursor is `${env:NAME}`; do not rewrite it to Claude's `${NAME}` or Codex's TOML env syntax.

## Unsupported in 0.1

- Terminal UI `.grok` paths and TOML MCP config.
- Plugins and marketplace import format.
- Cloud Agents skill sync.
- OAuth login flow for MCP.
