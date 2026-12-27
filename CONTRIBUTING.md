# Contributing to AgentDock

AgentDock is a local-first desktop manager for AI Agent Skills, MCP servers, configurations, and developer environments. Contributions are welcome — especially verified Agent adapters, security rules with benign/dangerous fixtures, and cross-platform fixes.

Before contributing, read [AGENTS.md](AGENTS.md) and [docs/architecture/overview.md](docs/architecture/overview.md). The product rules there are part of the code review.

## Development setup

Prerequisites:

- Node.js 22.14+ and pnpm 10+
- Rust stable (1.92+; developed with 1.101)
- Platform prerequisites for Tauri 2 (on Windows: MSVC Build Tools and WebView2; on macOS: Xcode command line tools; on Linux: WebKitGTK/GTK development packages)
- Git

```bash
git clone https://github.com/<owner>/<repo>.git
cd AgentDock
pnpm install
cargo fetch
```

Run the desktop app in development:

```bash
pnpm dev
```

Build front-end and run tests:

```bash
pnpm typecheck
pnpm lint
pnpm test
pnpm build
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --all-targets
```

The CLI can be built independently:

```bash
cargo build -p agentdock-cli
```

## Ground rules

- **Real implementations only.** Do not add mock progress, invented scan findings, fabricated GitHub metrics, placeholder versions, or demo data behind product UI.
- **Files change only through plans and transactions.** Every write needs a diff, original hashes, a backup, and rollback. Never add a Tauri command that writes a path supplied directly by the frontend.
- **No skill scripts are executed.** Source inspection, scanning, installation, and updates must remain static. Only an explicit MCP connection test starts a process, and tests never call tools.
- **No new secret exposure.** Do not log env/header values, place tokens in SQLite, or send raw config values into frontend global state.
- **No unverified paths.** Adapter defaults must be backed by official documentation or public source and recorded in `docs/adapters/` with a verification date. Mark uncertain behavior `Needs verification`.
- **Do not copy incompatible code.** Check the license before borrowing code or tests. Record attribution.
- **No automatic publishing.** Do not create releases, push tags, or change the license without the project owner's explicit approval.

## Adding or changing an Agent adapter

1. Add a note under `docs/adapters/` with official source URLs, verification date, exact paths, config shape, scopes, capabilities, and explicit unknowns.
2. Implement `AgentAdapter` in `crates/agentdock-adapters` without embedding adapter-specific rules in core or Tauri.
3. Add fixtures under `tests/fixtures/` and unit/integration tests using temporary directories (never real home config).
4. Update `docs/adapters/compatibility-matrix.md` and the Phase 2 task list.
5. Run all checks above and include results in the pull request.

## Adding a static security rule

- Give it a stable `SEC-*` ID, a clear severity, category, explanation, remediation, and rule-version update.
- Add a benign fixture that should **not** trigger and an unsafe fixture that should.
- Rules must report file path and line number and never execute content.
- Path/archive integrity failures block installation; other findings are evidence and should not be disguised as an opaque score.

## Pull requests

- Keep changes focused. Do not mix refactors with behavior changes unless necessary.
- Describe what you changed, how it was verified, and what remains unknown.
- Include platform details for OS-specific behavior. CI covers Windows, macOS, and Linux; state if you could not run a platform locally.
- Never weaken assertions, disable strict TypeScript, add `any`, or silence Clippy across the board to make checks pass.

## Commit style

Conventional commits such as `feat(skills): ...`, `fix(backup): ...`, `docs(adapters): ...` are preferred but not mandatory. Do not commit generated secrets, local databases, logs, or real user configuration.

## License

The project license is a release decision for the owner. The current candidate is Apache-2.0; by contributing you agree that your contribution may be distributed under the final project license once confirmed. Do not add third-party code under an incompatible license.
