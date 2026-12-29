# OpenCode adapter notes

Verified: 2026-12-29.

## Official sources

- [Skills](https://opencode.ai/docs/skills/) — global/project skill roots and `.claude`/`.agents` compatibility discovery.
- [MCP servers](https://opencode.ai/docs/mcp-servers/) — V2 `mcp.servers` local/remote entries.
- [Config](https://opencode.ai/docs/config/) — `opencode.json(c)` locations and precedence.
- [CLI](https://opencode.ai/docs/cli/) — `opencode run` non-interactive execution.
- [Agents](https://opencode.ai/docs/agents/) — built-in `plan` and `build` agents, permissions, and custom agent locations.

## Paths used by AgentDock

| Purpose | Default | Override |
| --- | --- | --- |
| CLI lookup | `opencode` on `PATH` | AgentDock custom CLI path |
| Config directory | `~/.config/opencode` | AgentDock custom config path |
| Global skills install root | `~/.config/opencode/skills` | Custom skills path or config dir |
| Project skills install root | `<workspace>/.opencode/skills` | Workspace selected by user |
| Global config / MCP | `~/.config/opencode/opencode.json(c)` | Custom config dir |
| Project config / MCP | `<workspace>/.opencode/opencode.json(c)` or `<workspace>/opencode.json(c)` | Workspace selected by user |
| Additional read-only discovery | `~/.claude/skills`, `~/.agents/skills`, `<workspace>/.claude/skills`, `<workspace>/.agents/skills` | Compatibility roots owned by other adapters |

OpenCode supports both JSON and JSONC and merges multiple config files. AgentDock reads and writes one highest-precedence existing file per scope (`.opencode` before a direct project file, preferring an existing `.jsonc`/`.json`). This is an adapter limitation relative to OpenCode's full merge semantics.

## MCP config shape

AgentDock targets OpenCode V2 config. Server entries live under `mcp.servers`:

```jsonc
{
  "mcp": {
    "servers": {
      "local": {
        "type": "local",
        "command": ["npx", "-y", "example-mcp-server"],
        "environment": { "API_KEY": "value" }
      },
      "remote": {
        "type": "remote",
        "url": "https://example.com/mcp",
        "headers": { "Authorization": "Bearer token" }
      }
    }
  }
}
```

- Local commands are arrays: the first item is the executable and the rest are arguments.
- Remote entries use the Streamable HTTP transport.
- `disabled` is read/written from AgentDock's per-server enabled flag.
- OpenCode per-server `timeout` objects are preserved as unknown fields but AgentDock's integer timeout field is not written.

## Task runner

The multi-agent runner invokes:

```text
opencode run --agent plan|build <prompt>
```

`plan` is selected for AgentDock read-only tasks and `build` for workspace-write tasks. The CLI's own permission configuration remains authoritative.

## Unsupported / not verified here

- OpenCode's multiple-config merge operation while editing; AgentDock edits only the selected highest-precedence file.
- Live invocation against an installed `opencode` binary; command construction is covered by code tests and the binary is absent on the verification host.
- Legacy V1 config layout and plugin management.
