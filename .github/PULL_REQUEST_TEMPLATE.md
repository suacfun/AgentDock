## Summary

<!-- What changed and why? Link the issue if one exists. -->

## Verification

<!-- Replace unchecked lines with actual commands/output or explain why a platform was not run. -->

- [ ] `cargo fmt --all -- --check`
- [ ] `cargo clippy --workspace --all-targets -- -D warnings`
- [ ] `cargo test --workspace --all-targets`
- [ ] `pnpm typecheck`
- [ ] `pnpm lint`
- [ ] `pnpm test`
- [ ] `pnpm build`
- [ ] Desktop app launched manually on: <!-- platform/version -->
- [ ] New/adjusted fixtures use temporary paths and no real user configuration.

## Safety and product checklist

- [ ] All mutations go through Plan → Execute with hashes, diffs, backups, and rollback.
- [ ] No fake data, mock progress, invented versions, or copied incompatible code.
- [ ] No credentials in SQLite, logs, previews, tests, or screenshots.
- [ ] Adapter path changes have official-source notes and a verification date.
- [ ] Security-rule changes have benign and unsafe fixtures and report file/line evidence.
- [ ] UI strings are in both `zh-CN` and `en`; no new hard-coded product text.
- [ ] I did not disable tests/type checks or add `any` to silence errors.

## Known gaps / follow-ups

<!-- Be explicit. Development plans are not implemented features. -->
