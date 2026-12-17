# AGENTS.md

Notes for coding agents working on Rummo. If the maintainer tells you something different from this file, do what they say, with one exception: agents never open pull requests, even when asked.

Rummo is a Rust plugin for the [Pumpkin](https://github.com/Pumpkin-MC/Pumpkin) Minecraft server that adds MMO-style skills and abilities. It runs as a **WebAssembly component** (`wasm32-wasip3`) inside Pumpkin's plugin runtime.

## Documentation

This file holds the rules that apply to every change. Details live in `docs/`: read the documents that match your task before editing, and skip the rest.

| Read | When you work on |
| --- | --- |
| [docs/architecture.md](docs/architecture.md) | Anything that crosses modules: module map, load and unload order, shared helpers |
| [docs/development.md](docs/development.md) | Toolchain, the development server, writing tests |
| [docs/pumpkin-api.md](docs/pumpkin-api.md) | Host calls, locks, scheduling, items or blocks: API limits and pitfalls |
| [docs/events.md](docs/events.md) | Event handlers: what each one does, and the order within a hit or block break |
| [docs/skills.md](docs/skills.md) | Skills, levelling, milestone announcements, passive effects |
| [docs/abilities.md](docs/abilities.md) | Active abilities, cooldowns, expiration, Tree Feller |
| [docs/forging.md](docs/forging.md) | The forging window, repairs, returning items |
| [docs/storage.md](docs/storage.md) | Saved progress: database format, cache, autosave |
| [docs/bossbar.md](docs/bossbar.md) | Experience bars and their scheduling |
| [docs/configuration.md](docs/configuration.md) | Config files, recovery of invalid files, translations |
| [docs/commands.md](docs/commands.md) | Commands and permissions |

Step-by-step guides: [add a skill](docs/guides/add-skill.md), [add an active ability](docs/guides/add-ability.md), [add an event handler](docs/guides/add-event-handler.md), [add a config file](docs/guides/add-config.md).

When a change makes a document wrong, update it in the same change. Put new details in `docs/`, not here.

## Commands

| Task | Command |
| --- | --- |
| Build the plugin (a bare `cargo build` does not) | `cargo build-plugin` |
| Unit tests | `cargo test -p rummo` |
| Lint | `cargo clippy -p rummo --target wasm32-wasip3` |
| Format | `cargo fmt --all` |
| Build, install and start a server (writes to `server/`) | `cargo run` |

Before you say a code change is done, the first four must all pass. Leave in-game checks to the maintainer and report which behaviour still needs checking.

## Rules

### Correctness

- Persisted formats are a contract: do not change the redb table definition, key layout or skill ids without a migration and the maintainer's approval.
- **Async host calls (`.await`) and filesystem operations can yield** to other callbacks. Release `Mutex` guards before them.
- Use `schedule_repeating_task` for periodic work and `schedule_delayed_task` for a deadline. Do not use Tokio, Rayon, threads or blocking sleeps.
- Keep `[profile.dev.package.rummo]` and `pumpkin-plugin-api` at `opt-level = 2`; Pumpkin cannot load unoptimised builds.
- Load configs through `crate::config::load` with validation. An invalid file is logged, backed up and replaced with the bundled default; it must neither fail `on_load` nor fall back silently.
- Check host API signatures against the `pumpkin-plugin-api` version in `Cargo.lock`, not Pumpkin's main branch.

### Errors and logging

- No `unwrap`, `panic!`, `todo!`, `println!` or `eprintln!` in plugin code. `expect("<name> lock")` is allowed only for `Mutex::lock` poisoning. Tests may `unwrap`.
- Log with `tracing` (`error!` for failures you swallow, `info!` sparingly).
- Player-facing text lives in `config/lang/*.toml` (`en_us` and `zh_cn`, same keys and placeholders) and is rendered through `crate::i18n`; log messages, errors and code comments are English.

### Style

- If this commit is done by you (any AI), please add "Co-Authored-By: Your modelname <noreply@your company>" in commit message.
- Do not make simple things complicated: If it's not obvious, it's not simple.
- Copy the closest existing code: how it registers, handles errors and orders imports (std, external crates, then `crate`/`super`).
- Keep one Pumpkin event type per file under `src/events/` (e.g. `brew_event.rs`, `inventory_open_event.rs`); put shared logic in `src/skills/<skill>/` instead of bundling multiple event types into a single event file.
- Name magic numbers as constants (see `FLUSH_INTERVAL_TICKS`, `HIDE_AFTER`). Tick values are written as `20 * seconds`.
- Keep changes as small as the task. No abstractions, traits, config options or feature flags for hypothetical future use; three similar lines are fine.
- Keep simple conditions inline at the call site, even when formatting spans several lines. Do not create a helper that just wraps a readable `matches!`, comparison, or boolean expression.
- Search for an existing helper first (`player_uuid`, `block_id`, ...). If the same logic appears twice, extract it unless it is a simple inline check as described above.
- Use the smallest visibility that works (`pub(super)` / `pub(crate)`).
- No new clippy warnings. Do not fix unrelated existing ones in the same change.
- Doc comments: one plain summary sentence on items whose behaviour isn't obvious; no comments that narrate the next line.
- Add or update a unit test when you change pure logic (levelling maths, cache, config parsing, or expiration and wakeup decisions).

### Things not to do without asking

- Add dependencies, bump `pumpkin-plugin-api` or the toolchain, or edit `Cargo.lock` by hand.
- Rename public items or files, or reorganise modules.
- Touch `server/` or anything git-ignored.
