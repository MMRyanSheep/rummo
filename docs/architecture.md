# Architecture

How the plugin is put together. Read this first when a change crosses modules.

## Module map

| Path | Responsibility | Details |
| --- | --- | --- |
| `src/lib.rs` | `Plugin` implementation: loads, registers and unloads everything. Also holds `vanilla_key`. | below |
| `src/commands.rs` | `/rummo`, its staff subcommands, and `/<skill>` commands | [commands.md](commands.md) |
| `src/events/` | Pumpkin event handlers and the entity-ID-to-player index | [events.md](events.md) |
| `src/skills/` | Skill types, levelling, announcements, passive effects | [skills.md](skills.md), [forging.md](forging.md) |
| `src/abilities/` | Active abilities, cooldowns, expiration | [abilities.md](abilities.md) |
| `src/storage/` | Progress cache and redb persistence | [storage.md](storage.md) |
| `src/ui/` | Per-player experience boss bars and `/<skill>` chat panels | [bossbar.md](bossbar.md), [commands.md](commands.md) |
| `src/config.rs`, `src/i18n.rs` | TOML loading and translations | [configuration.md](configuration.md) |
| `config/` | Default configs and language files, embedded with `include_str!` | [configuration.md](configuration.md) |
| `tools/run-server/` | Native development launcher | [development.md](development.md) |
| `wiki/` | Player-facing VitePress site (Chinese), deployed from `main` | `wiki/package.json` |

## Lifecycle

`on_load` runs in dependency order. What matters when adding a step:

1. Most configs and the translations load first. `i18n::load` precedes anything that renders text.
2. `SkillManager::initialize` opens the database, loads players who are already online and starts the autosave.
3. `commands::register` and `mining::register` need the initialized `SkillManager`.
4. Event handlers are registered, then the periodic tasks are scheduled.

An `Err` from any step stops the plugin from loading, so return one only when the plugin cannot work at all.

`on_unload` clears the static state (active abilities, player index, Tree Feller claims, placed ores, brewing stand
tracking) and calls `SkillManager::shutdown`, which saves progress before it removes the boss bars. If you add static
state that must not survive a reload, clear it here.

## How a gain in experience flows

```text
event handler
  -> SkillManager::add_exp
     -> SkillStorage::update           change the cache, mark the row pending
     -> BossBarManager::experience_updated   queue a render
     -> if the level changed: level-change handler, then milestone announcement
  ... up to 30 seconds later ...
  -> SkillStorage::flush_pending       write pending rows to redb
```

## Shared state

Managers live in `static` mutexes, or in an `Arc` passed to the handlers that need it. The plugin runs on one thread,
but callbacks interleave at every yield point. See [Yielding and locks](pumpkin-api.md#yielding-and-locks) before
touching shared state.

## Shared helpers

| Helper | Use |
| --- | --- |
| `crate::vanilla_key` | Strip `minecraft:`; returns `None` for other namespaces, so custom items never match vanilla ones |
| `placed_ore_tracker::block_id` | Strip `minecraft:` but keep other namespaces intact |
| `skill_manager::player_uuid`, `to_pumpkin_uuid` | Convert between the host UUID and the `u128` used as a key |
| `player_index::get_player` | Find an online player from an entity ID without scanning everyone |
| `axes::is_axe`, `swords::is_sword`, `maces::is_mace`, `spears::is_spear` | Recognise vanilla tools |
