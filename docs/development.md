# Development

## Toolchain

`rust-toolchain.toml` pins the Rust version and the `wasm32-wasip3` target, and uses the `minimal` profile. If
formatting or linting is missing, run `rustup component add rustfmt clippy`.

The workspace's default member is `tools/run-server`, so a bare `cargo build` builds the launcher, **not** the plugin.
`cargo build-plugin` is an alias defined in `.cargo/config.toml`.

`rummo` and `pumpkin-plugin-api` are built at `opt-level = 2` even in the dev profile, because Pumpkin's Wasm runtime
cannot compile the unoptimised event bindings.

## Running a server

`cargo run` starts `tools/run-server`, which:

1. Finds Pumpkin: `PUMPKIN_EXE` if set, otherwise `server/pumpkin` (`server/pumpkin.exe` on Windows).
2. Builds the plugin, with `--release` when the launcher itself was built in release mode.
3. Copies the result to `plugins/rummo.wasm` next to the executable.
4. Starts Pumpkin in its own directory, passing on any extra arguments.

The default launch therefore writes to `server/`, which agents may not do without asking.

## Tests

Unit tests sit in a `tests` module at the bottom of the file they cover and run natively. Code that needs a running host
cannot be tested this way, so keep decisions in pure functions and pass in what varies:

- Random rolls: `reduce_fall_damage` draws the number, `reduce_fall_damage_with_roll` takes it as an argument.
- Time: methods such as `take_expired(now)` receive an `Instant` instead of reading the clock.
- State machines: `SessionTable` in `forging/window.rs` is generic, so tests run it without a real inventory.
