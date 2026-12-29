# Gemini CLI adapter notes

Verified: 2026-12-29.

## Official sources

- [Agent Skills](https://raw.githubusercontent.com/google-gemini/gemini-cli/main/docs/cli/skills.md) — user/workspace skill locations and `.agents/skills` aliases.
- [MCP servers with Gemini CLI](https://raw.githubusercontent.com/google-gemini/gemini-cli/main/docs/tools/mcp-server.md) — top-level `mcpServers` settings and stdio/SSE/Streamable HTTP transports.
- [Headless mode](https://geminicli.com/docs/cli/headless/) and [CLI cheatsheet](https://raw.githubusercontent.com/google-gemini/gemini-cli/main/docs/cli/cli-reference.md) — `-p` non-interactive execution and exit codes.
- [Configuration](https://geminicli.com/docs/reference/configuration/) — user and project settings layers.

The official site notes that unpaid-tier Gemini CLI users were migrated to Antigravity CLI in June 2026. This adapter targets the documented `gemini` executable and `settings.json` layout; it does not claim Antigravity parity.

## Paths used by AgentDock

| Purpose | Default | Override |
| --- | --- | --- |
| CLI lookup | `gemini` on `PATH` | AgentDock custom CLI path |
| Config directory | `~/.gemini` | AgentDock custom config path |
| Global skills install root | `~/.gemini/skills` | Custom skills path or config dir |
| Project skills install root | `<workspace>/.gemini/skills` | Workspace selected by user |
| Global settings / MCP | `~/.gemini/settings.json` | Custom config dir |
| Project settings / MCP | `<workspace>/.gemini/settings.json` | Workspace selected by user |
| Additional read-only discovery | `~/.agents/skills`, `<workspace>/.agents/skills` | Compatibility alias owned by other adapters |

Gemini CLI reads `.agents/skills` with higher precedence than `.gemini/skills` in the same tier. AgentDock installs into the vendor-specific `.gemini` root and reports `.agents` as read-only, so a Gemini install does not silently become a Codex install.

## MCP config shape

Global and project settings use top-level `mcpServers`. AgentDock reads and writes:

```json
{
  "mcpServers": {
    "local": {
      "command": "npx",
      "args": ["-y", "example-mcp-server"],
      "env": { "API_KEY": "value" },
      "timeout": 30000
    },
    "remote": {
      "httpUrl": "https://example.com/mcp",
      "headers": { "Authorization": "Bearer token" }
    },
    "legacy": {
      "url": "https://example.com/sse"
    }
  }
}
```

- `command`/`args`/`env`/`cwd` map to stdio.
- `httpUrl` maps to Streamable HTTP; `url` maps to legacy SSE.
- `timeout` is mapped to and from AgentDock's integer timeout field.
- AgentDock does not write Gemini's separate `mcp-server-enablement.json`; disabling a server must be done in Gemini CLI.

## Task runner

The multi-agent runner invokes:

```text
gemini --output-format text --approval-mode plan|auto_edit --skip-trust -p <prompt>
```

`plan` is used for AgentDock read-only tasks and `auto_edit` for workspace-write tasks. `--skip-trust` is passed for the user-selected workspace so a non-interactive run is not blocked by an interactive folder-trust prompt.

## Unsupported / not verified here

- Extension or built-in skill management.
- Writing Gemini's per-server enablement file or OAuth/trust state.
- Local-scope skills or MCP entries.
- Live invocation against an installed `gemini` binary; command construction is covered by code tests and the binary is absent on the verification host.
