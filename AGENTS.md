# AGENTS.md

Rummo is a Rust WebAssembly (`wasm32-wasip3`) plugin for the Pumpkin Minecraft server (`pumpkin-plugin-api` from `feat/v0.3-plugin-api`, WIT `pumpkin:plugin@0.3.0`).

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