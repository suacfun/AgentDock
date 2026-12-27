# Security policy

## Reporting a vulnerability

Please use GitHub's **private vulnerability reporting** for this repository once the public repository exists. Do not open a public issue containing exploit details, credentials, or real user configuration.

Include:

- affected version and commit;
- operating system;
- a minimal reproduction using synthetic paths/fixtures;
- impact and the trust boundary crossed;
- any suggested fix or mitigation.

We aim to acknowledge reports within 5 business days. This is a small open-source project; timelines are best-effort and are not a warranty.

## Scope

In scope:

- path traversal or archive escape in imports;
- transaction bypass, destructive unbacked writes, or rollback failures;
- leaking secrets through logs, IPC, previews, diagnostics, or exports;
- command/argument injection in MCP tests or external-link opening;
- Tauri CSP/capability issues that give a remote page local IPC access;
- privilege escalation on the local machine caused by AgentDock;
- false statements in the UI about scan coverage or safety.

Out of scope for a vulnerability report:

- a third-party Skill or MCP server doing something harmful when a user manually runs it outside AgentDock (report to that project, but tell us if AgentDock misrepresented the risk);
- missing hardening that has no concrete impact;
- unsupported old MCP standalone HTTP+SSE transport being unavailable;
- unsigned installers triggering normal OS warnings (this is documented, not a surprise).

## Security model

See [docs/architecture/security-model.md](docs/architecture/security-model.md). Important limitations:

- Static scanning is heuristic evidence, not antivirus or a safety guarantee.
- v0.1 has no automatic updates and no backup encryption.
- MCP connection tests discover capabilities only and never call tools.
- AgentDock modifies only paths authorized through adapter declarations or user-selected sources and always uses a plan, backup, and rollback.
- No credentials are stored in SQLite or intentionally written to logs.
- Tauri capabilities are minimal (`core:default`); there is no shell, filesystem, HTTP, or process plugin permission.

## Backups and sensitive data

Backups can contain agent configuration including credentials. They stay under the AgentDock app data directory and may be read by processes running as your OS user. Use OS account protection and disk encryption. Delete backups you no longer need. Exported diagnostic reports and configuration bundles must be reviewed before sharing.

## Release status

No formal third-party security audit has been completed. Do not describe AgentDock as audited or "guaranteed safe". No code-signing or notarization claim is made until an artifact is actually signed and verified.
