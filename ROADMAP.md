# Roadmap

This roadmap is a plan, not a statement of delivered functionality. The actual status and verification evidence live in [docs/development/task-list.md](docs/development/task-list.md).

## v0.1.0 — usable local core

Goal: a reliable local-first manager for Codex, Claude Code, and Cursor.

- Tauri 2 desktop shell with production-quality, compact UI.
- Codex, Claude Code, Cursor, Gemini CLI, and OpenCode adapters with verified paths and capability flags.
- Skills: local/ZIP/GitHub import, metadata parsing, security scan, plan/diff, copy install, distribution, managed removal, automatic backup/rollback.
- MCP: read/import server configs, form/JSON edits with diff, safe plan execution, stdio and Streamable HTTP diagnostics, list tools/resources/prompts.
- Backup/restore with previews and redaction.
- Environment diagnostics, operation log, settings persistence.
- Independent CLI covering the same core operations.
- Windows installer, CI for Windows/macOS/Linux, tests and docs.
- Explicit unresolved limits documented.

## v0.2.0 — better management

- Skill update checks and diff preview, explicit rollback to prior versions.
- Skill enable/disable using native mechanisms where verified.
- Optional visibility of external skills and user-confirmed adoption.
- Project workspaces and lock files (`agentdock.lock.json`).
- Richer MCP editor, tool schema viewer, safer timeout/cancellation.
- CLI parity expansion and import ergonomics.

## v0.3.0 — ecosystem

- Verifiable community registry (JSON Schema, source commits, hashes).
- Cache/ETag/rate-limit handling; no fabricated ratings/downloads.
- Adapter SDK documentation and third-party adapter examples.
- Better diagnostics reports.

## v0.4.0 — team workflows

- Team configuration sharing and integration with existing skill repositories.
- Broader agent adapters (Gemini CLI, OpenCode, Windsurf, GitHub Copilot, Cline, Roo Code) after per-adapter verification.
- Policy-friendly configuration export/import.

## v1.0.0 — stable infrastructure

- Stable API and migration guarantees for core crates.
- Signed updates (only after signature verification is implemented).
- Security review, performance benchmarks, accessibility audit.
- Stable cross-platform packaging and release process.

## Deliberately out of scope for v0.1

- Hosted accounts, payments, or a centralized user database.
- Automatic execution of downloaded scripts.
- Full-disk scanning.
- Treating static analysis as a malware guarantee.
- Publishing under the working AgentDock name without resolving the naming conflict.
