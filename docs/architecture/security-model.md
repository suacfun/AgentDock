# Security model

Status: baseline for v0.1. This document describes implemented invariants and explicit limitations. Static scanning is evidence, not a guarantee.

## 1. Trust boundaries

| Boundary | Untrusted input | Enforcement |
| --- | --- | --- |
| WebView → Tauri | Every command argument | Typed Rust deserialization, schema validation, allowlisted roots, server-side plans |
| Imported skill | Every path, file, symlink, script, Markdown instruction | Path checks, archive limits, static scan, no execution, explicit confirmation |
| GitHub/ZIP source | Archive paths, sizes, redirects, branch/ref strings | HTTPS only, URL parsing, safe extraction limits, network timeouts |
| MCP configuration | Command/args/env/URL/headers | No shell interpolation, command existence checks, explicit test action, timeout, own-process-only management |
| Config target file | Existing comments, unknown keys, concurrent edits | Parsed minimal edits, hash re-check, diff, automatic backup, rollback |
| MCP server response | Tools/resources/prompts JSON | Display data only; no auto call; no execution of returned instructions |

## 2. Local-first defaults

- No account, telemetry, cloud API, or auto-update execution.
- No network on startup. Network is used only for user-initiated GitHub import, update checks, or remote MCP tests.
- No secrets in SQLite or logs. Credential-like config values are masked in list/preview/log paths.
- App data directory contains only metadata, library copies, backups, cache, and logs.
- Files created by AgentDock are private to the current user where the OS supports permissions. Backups are not encrypted by v0.1; the UI must state that backups may contain sensitive configuration and must be protected by the user's OS account and disk encryption.

## 3. Filesystem safety

- `safe_join(root, relative)` rejects absolute paths, `..` components, prefixes, NUL bytes, and any canonicalized result outside the canonical root.
- Skill path discovery only walks declared adapter roots or user-selected workspaces. There is no whole-disk scanning command.
- Install targets must be under an adapter's official/approved skill root. Remove targets must match a recorded installation receipt.
- Symlinks are not followed during archive extraction. A symlink or other special file inside a skill is reported as a finding; it must not be silently dereferenced.
- ZIP extraction limits (v0.1): at most 5,000 entries, 100 MiB compressed input, 200 MiB total uncompressed, 25 MiB per file, path depth 64. Path traversal, duplicates after normalization, and unsupported entry types abort extraction.
- GitHub downloads use HTTPS and the API's zipball endpoint. HTTP status, rate limiting, size, and content-type failures are surfaced with actionable errors.
- Temp staging lives under the app cache. Files are copied to their target only after scan and plan confirmation.

## 4. Configuration transactions

A mutation cannot occur without a pending plan. Plans contain:

- plan UUID, type, summary, expiry;
- for each file: target path, operation, expected original SHA-256 (for existing files), new SHA-256, diff preview, and payload;
- security report when applicable;
- metadata needed for receipts.

Before writing, execute re-checks the plan expiry and each existing file's SHA-256. A mismatch aborts with `concurrent_modification`.

Commit algorithm per file:

1. If the target exists, copy it into the backup store and fsync its manifest.
2. Write new bytes to a temporary file in the target's directory, flush, and compute hash.
3. Use tempfile persistence (atomic replace on supported platforms) or create a new file for creation.
4. Re-read and verify the on-disk SHA-256.
5. Update the in-memory rollback journal.

On any failure: created files are removed, replaced/deleted files are restored from the backup copies, verified, and the operation is recorded as `rolled_back`. A crash before manifest completion leaves an operation record that can be inspected; the plan is never replayed automatically.

For JSON/TOML edits, updates are made through parsed structures. Unrelated keys are preserved. TOML uses `toml_edit` to retain comments/formatting. JSONC uses `jsonc-parser` AST/CST editing where available; if a file cannot be edited without discarding comments, the mutation fails rather than flattening it silently.

## 5. Skill static scanner

Rules are identified by stable IDs and versioned. A finding always includes file, line if applicable, evidence, explanation, recommendation, and severity. A resource with no finding is reported as "no findings", not "safe".

Initial rule families:

- `SEC-PATH-*`: path traversal, absolute paths, unsafe archive entry, symlink/special file. Critical → blocks install.
- `SEC-ARCHIVE-*`: entry/size/ratio limits. Critical/high → blocks install.
- `SEC-EXEC-*`: executable binary magic, download-and-execute constructs, encoded PowerShell, `eval` with decoded content.
- `SEC-CRED-*`: access to SSH keys, cloud credentials, browser credential stores, `.env`, keychain commands, credential prompt utilities.
- `SEC-NET-*`: outbound network calls in bundled scripts, especially combined with credential reads.
- `SEC-FS-*`: destructive deletes, recursive permission/ownership changes, system config edits.
- `SEC-PROMPT-*`: Markdown text instructing an agent to ignore higher-priority instructions, hide behavior from the user, or exfiltrate secrets.
- `SEC-META-*`: frontmatter script/tool grants (`allowed-tools`, hooks) that deserve review.

Limits: scanner is heuristic, cannot understand all obfuscation, native binaries, or runtime-generated behavior. It does not execute files. Unknown/binary/unsupported files are listed as not fully scanned. The UI must show the limitations and the exact rule version.

## 6. MCP execution safety

- A connection test is a user action. The backend shows the exact command, args preview, cwd, env key names, and timeout in the UI before the test button confirms.
- Launch uses `std::process::Command`/`tokio::process::Command` with arguments as an array, never a shell string.
- Command resolution is checked before spawning. Missing executable, cwd, or required env results in a distinct error.
- The test process is owned by the test task. AgentDock tracks its PID/token and only terminates its own child tree on timeout/cancel. It never kills by process name.
- A test does not call tools. It performs discovery and reads lists only.
- Tools/resources/prompts returned by a server are untrusted content. AgentDock shows them; it does not follow their instructions.
- Legacy standalone HTTP+SSE is not supported in 0.1 and is reported as such. Streamable HTTP handles SSE framing within the single endpoint.

## 7. Tauri / IPC boundary

- `capabilities/default.json` uses only core defaults. No shell, filesystem, HTTP, process, dialog, clipboard-write, or updater plugin is enabled by default.
- Commands are domain-specific. There is no `read_file`, `write_file`, `run_command`, or arbitrary `http_get` IPC command.
- Inputs that name paths are validated against allowed roots or are explicit user-selected import sources. Reading a skill file requires a path already known to the backend as a skill root/member.
- The frontend never receives raw env/header values from stored MCP configs. Secrets typed into a form are sent only to the specific plan/execute command and not put into global state or logs.
- `SKILL.md` and file previews are rendered as inert preformatted text, never as HTML/Markdown with active content. A rich Markdown renderer is intentionally not used in v0.1.
- External links are opened by a validated URL command using the OS browser, never by a remote page invoking local IPC.
- CSP: `default-src 'self'`; `script-src 'self'`; `connect-src 'self' ipc: http://ipc.localhost`; no remote script/font origins. `style-src 'self' 'unsafe-inline'` is currently required because React uses style attributes for layout dimensions; it is a style-only allowance, not a script allowance. Tightening to hash/nonce-only styles is a follow-up. Vite dev hot reload may need a dev-only localhost WebSocket allowance.

## 8. Logging and diagnostics

- Structured logs include timestamp, level, module, operation ID, and stage. They exclude env values, auth headers, URL queries with tokens, and raw config contents.
- Log export redacts paths under the user's home to a placeholder where configured and removes credential-shaped fields.
- Operation records keep type, status, progress units (not invented totals), error code, timestamps, and plan/transaction references.
- Diagnostic reports list tool names, versions, and paths, not shell histories or environment dumps.

## 9. Release and update security

- v0.1 does not auto-update. The update page can only report that automatic updates are not implemented.
- Future updates must verify signed artifacts before execution.
- No release claims code signing/notarization unless an artifact is actually signed and verified.
- Backups and exported configuration bundles exclude known credential fields. Because reliable detection is imperfect, the UI asks the user to review exports.
- Dependency audit results are real tool output; vulnerabilities are triaged, not hidden.

## 10. Explicit v0.1 limitations

- No legacy standalone MCP HTTP+SSE client.
- No cryptographic backup encryption.
- No takeover/automatic ownership of manually installed skills; import creates a managed library copy.
- No per-file symlink following inside a skill.
- No native disable toggle for Claude Code/Cursor in the first implementation; Codex native disable is implemented.
- No automatic update execution.
- Static scanning does not replace code review, sandboxing, or antivirus.
- No formal third-party security audit has been completed.
