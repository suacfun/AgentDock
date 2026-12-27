# Claude Code adapter notes

Verified: 2026-12-27.

## Official sources

- [Extend Claude with skills](https://code.claude.com/docs/en/skills.md) — skill locations, frontmatter extensions, supporting files, native settings override.
- [Connect Claude Code to tools via MCP](https://code.claude.com/docs/en/mcp.md) — scopes and precedence, JSON schemas, transport fields, variable expansion.
- [Settings](https://code.claude.com/docs/en/settings.md) — config directory behavior on Windows and `CLAUDE_CONFIG_DIR`.
- [Explore the .claude directory](https://code.claude.com/docs/en/claude-directory.md) — files Claude Code owns, including `~/.claude.json`.

## Paths used by AgentDock

| Purpose | Default | Override |
| --- | --- | --- |
| CLI lookup | `claude` on `PATH` | AgentDock custom CLI path |
| Config directory | `~/.claude` (`%USERPROFILE%\.claude` on Windows) | `CLAUDE_CONFIG_DIR`, then AgentDock custom root |
| Global skills root | `<config-dir>/skills` | Custom root |
| Project skills root | `<workspace>/.claude/skills` | Workspace selected by user |
| Project MCP file | `<workspace>/.mcp.json` | Workspace selected by user |
| User MCP file | `<config-dir>/.claude.json` (`~/.claude.json` by default) | Config dir / custom root |
| Local MCP | current project entry under `projects[<path>].mcpServers` in `.claude.json` | Read in 0.1; not an install target |
| Settings | `<config-dir>/settings.json` and project `.claude/settings*.json` | Native disable toggle not yet implemented |

Claude Code uses strict JSON for settings and `.mcp.json`; comments/trailing commas are syntax errors. The adapter therefore parses these as JSON and may preserve JSONC only through the shared parser for resilience. If a file is malformed, AgentDock reports the parse location and does not write.

## Config shape

User scope (`.claude.json` root):

```json
{
  "mcpServers": {
    "docs": {
      "type": "http",
      "url": "https://example.com/mcp",
      "headers": { "Authorization": "Bearer ${DOCS_TOKEN}" }
    },
    "local": {
      "type": "stdio",
      "command": "npx",
      "args": ["-y", "example-mcp-server"],
      "env": { "API_KEY": "${API_KEY}" }
    }
  }
}
```

Project scope (`.mcp.json`):

```json
{
  "mcpServers": {
    "shared": {
      "type": "http",
      "url": "https://example.com/mcp"
    }
  }
}
```

A `url` without `type` is invalid in Claude Code. AgentDock always writes `type: "http"` for Streamable HTTP and `type: "stdio"` for stdio. Legacy `sse` is read/displayed but not created by the 0.1 UI.

## Skills

- Standard fields plus Claude extensions are preserved as YAML values, including unknown fields.
- `allowed-tools` can be a space/comma-separated string or YAML list; the parser accepts both and retains the raw value.
- If `name` is absent, Claude Code falls back to the directory name. AgentDock mirrors that for scanning, while still marking standard-conformance warnings.
- The adapter reads project skill roots and reports them with `scope = project`.
- Native disable: `skillOverrides` lives in settings (for example `.claude/settings.local.json`). The 0.1 adapter reads it for display only; AgentDock does not claim to toggle it.

## Detection semantics

- CLI `claude --version` is run with a timeout for version evidence only.
- A config directory without a CLI yields `ConfigOnly`, not installed.
- A CLI without any config yields `Installed`.
- Filesystem permission errors are surfaced as `PermissionDenied`; they are not silently treated as "not installed".

## Unsupported in 0.1

- Plugin, enterprise, managed, additional-directory, and claude.ai-synced skills.
- Claude MCP OAuth login and headersHelper execution.
- Local-scope project MCP editing.
- Native skill override toggling and hook editing.
- Cloud/Cowork skill sync.
