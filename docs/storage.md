# Storage

Skill progress is cached in memory and persisted to `skills.redb` in the plugin data folder.

## Files

| File | Responsibility |
| --- | --- |
| `src/storage/mod.rs` | `SkillStorage`: ties the cache to the database and schedules the autosave |
| `src/storage/cache.rs` | `SkillCache`: pure state, with no I/O |
| `src/storage/sqlite.rs` | redb access. Despite the file name, SQLite is not used |

## Format

The table `skills` maps `(player_uuid: u128, skill_id: &str)` to `(level: u32, experience: u32)`.

This is a contract with existing servers: do not change the table definition, key layout or skill ids without a migration
and the maintainer's approval. Rows with an unknown skill id are skipped when reading and left in the file. A missing row
means level 1 with no experience.

## Cache

- **Join** loads all of a player's skills. Progress of an offline player is loaded on demand.
- **Update** changes the cached value and marks the row pending.
- **Leave** evicts the player, unless they still have pending or in-flight rows; those are evicted after the save.

Database reads can yield, so another callback may fill the cache during a load. `finish_load`,
`resolve_progress_after_load` and `update_after_load` prefer a cached value over the one just read.

## Saving

`SkillDatabase` opens `skills.redb` once during `SkillManager::initialize` and keeps the `redb::Database` handle open for
the plugin's lifetime so reads and flushes do not pay per-operation open/close overhead.

Autosave runs every `FLUSH_INTERVAL_TICKS` (30 seconds). `begin_flush` takes the pending rows and prevents a second flush
from starting. Periodic flushes commit with `Durability::None` (no `fsync`) to avoid blocking server ticks while still
making evicted offline players readable from redb. If a commit fails, `finish_flush` puts the rows back without
overwriting newer values. `shutdown` commits any remaining pending rows with `Durability::Immediate` (flushing earlier
non-durable commits to disk even when no new rows are pending) and drops the storage handle so redb closes cleanly when
the plugin unloads. Normal shutdown loses no progress, while an abrupt server crash or power loss can lose uncommitted
durability changes made since startup.
