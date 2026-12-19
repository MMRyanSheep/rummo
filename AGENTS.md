# AGENTS.md

Rummo is a Rust WebAssembly (`wasm32-wasip3`) plugin for the Pumpkin Minecraft server (`pumpkin-plugin-api` 0.3.x, WIT `pumpkin:plugin@0.2.0`).

If the maintainer overrides this file, follow them — **except** agents never open pull requests, even when asked.

## Commands

Run all four before finishing a code change (bare `cargo build` builds `tools/run-server`, not the plugin):

```sh
cargo fmt --all
cargo clippy -p rummo --target wasm32-wasip3 -- -D warnings
cargo test -p rummo
cargo build-plugin
```

Leave in-game verification to the maintainer and report what needs testing in-game.

## Hard Rules

- **Commits:** AI-authored commits must include `Co-Authored-By: <model> <noreply@<company>>`.
- **Protected scope (ask first):** Do not modify `server/`, git-ignored files, `Cargo.lock`, dependencies, toolchain, or rename public items / reorganize modules.
- **Persistence contract:** Never change the `skills.redb` schema, key layout, or existing `SkillType` IDs without a migration and maintainer approval.
- **Configs:** Load via `crate::config::load` with validation (invalid files are backed up and replaced with bundled defaults). Any new key in an existing config must have a default (`#[serde(default)]` or merge) so existing servers are not reset.
- **Localization:** Player-facing text lives in `config/lang/*.toml` via `crate::i18n`; logs, errors, and code comments are English.
- **Lifecycle:** Clear any new `static` state in `on_unload` if it must not survive reload.
- **Host APIs:** Check signatures against the `pumpkin-plugin-api` version in `Cargo.lock`, never Pumpkin's `main` branch.

See [docs/pumpkin-api.md](docs/pumpkin-api.md) for Pumpkin Wasm host pitfalls and deliberate non-vanilla workarounds.
