# AGENTS.md

## Commands

Run from the repository root.

- Build: `cargo build`
- Check (typecheck): `cargo check`
- Test, all: `cargo test`
- Test, one: `cargo test <test-name>`
- Lint: `cargo clippy --all-targets -- -D warnings`
- Format check: `cargo fmt --check`

Run `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo check`, and the tests for files you touched before calling a task done.

## Stack

Rust, edition 2024. Package manager is `cargo`. Single binary crate; dependencies (`dirs`, `libc`, `serde`, `smithay-client-toolkit`, `toml`, `wayland-client`) are declared in `Cargo.toml`.

## Boundaries

- Never edit `target/` by hand — it is generated and gitignored.
- Never commit secrets.
- Ask before adding a dependency, changing the edition or toolchain, or adding CI.

## Git

- Conventional Commits (e.g. `feat: …`, `fix: …`).
- Work on the currently checked-out branch. Do not create, switch, or delete branches unless explicitly instructed.

## Git hooks

Enable the pre-commit hook once per clone:

```sh
git config core.hooksPath .githooks
```

The hook (`.githooks/pre-commit`) runs on every `git commit` and blocks the commit unless `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` both pass. It is check-only and fails closed if the Rust toolchain is missing. The hook checks both the whole working tree and the staged snapshot, so fix and re-stage before committing. Use `git commit --no-verify` only in an emergency, and fix the underlying lint or formatting failure afterwards.
