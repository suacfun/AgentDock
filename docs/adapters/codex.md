# Codex adapter notes

Verified: 2026-12-27.

## Official sources

- [Build skills](https://learn.chatgpt.com/docs/build-skills.md) — skill anatomy, codex discovery roots, native disable mechanism, optional `agents/openai.yaml`.
- [Configuration Reference](https://learn.chatgpt.com/docs/config-file/config-reference.md) — config file locations, trusted-project behavior, `[mcp_servers.<id>]` fields, `[[skills.config]]` fields.
- [Skills & Plugins](https://learn.chatgpt.com/docs/skills-and-plugins.md) — product-level skill/plugin distinction (reviewed for terminology, not used as a path source).

## Paths used by AgentDock

| Purpose | Default | Override |
| --- | --- | --- |
| CLI lookup | `codex` on `PATH` | AgentDock custom CLI path |
| Global config file | `~/.codex/config.toml` | `$CODEX_HOME/config.toml`, then AgentDock custom config root/file |
| Project config | `<workspace>/.codex/config.toml` | Workspace selected by user |
| Global skills root | `~/.agents/skills` | AgentDock custom skills root |
| Project skills root | `<workspace>/.agents/skills` | Workspace selected by user |
| Admin/system skills | `/etc/codex/skills`, bundled | Read-only / not managed in 0.1 |

`CODEX_HOME` is an official configuration-home relocation. AgentDock treats it as environment-level input, not as a user profile. WSL environments must set a different `HOME`/workspace and are modeled as separate environments; AgentDock does not translate Windows paths into WSL paths.

## Config format

```toml
[mcp_servers.my_server]
command = "npx"
args = ["-y", "example-mcp-server"]
env = { API_KEY = "${API_KEY}" }
cwd = "C:/work/project"
enabled = true

[mcp_servers.remote]
url = "https://example.com/mcp"
http_headers = { Authorization = "Bearer ${TOKEN}" }
enabled = true
```

Write rules implemented by the adapter:

- stdio: `command`, `args`, optional `env`, `cwd`, `enabled`.
- Streamable HTTP: `url`, optional `http_headers`, `enabled`.
- Existing entries in the file are preserved; only the edited server table is replaced.
- Unknown fields that AgentDock parsed from an existing entry are preserved for edits when possible.
- The adapter does not write legacy standalone SSE. A server imported with `transport = "sse"` is reported as unsupported for Codex rather than coerced to HTTP.
- `[[skills.config]]` native disable entries use exactly one selector `path` or `name` plus `enabled`.

## Detection semantics

- `Configured`: CLI found and a config or skill location exists.
- `Installed`: CLI found, no config evidence yet.
- `ConfigOnly`: CLI not found, but a config directory/file exists. This is a residual/config-only state and is not counted as installed.
- `NotInstalled`: no CLI and no config.
- `UnsupportedVersion`: version output exists but cannot be parsed/meets a declared minimum. No minimum is enforced in 0.1 unless explicit adapter constraints are added.
- `Unknown`/`PermissionDenied`: filesystem errors that cannot be classified.

## Unsupported in 0.1

- Plugin/curated skill package management.
- Admin/system and bundled skill editing.
- WSL interop.
- `features` / `oauth` / advanced per-tool approval settings; they are preserved when untouched, not exposed in the editor.
- Codex MCP OAuth flows.
