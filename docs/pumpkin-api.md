# Pumpkin plugin API

Host behaviour that is easy to get wrong. It applies to the version in `Cargo.lock` (`pumpkin-plugin-api` 0.3.x, WIT
`pumpkin:plugin@0.2.0`).

## Finding signatures

Use the crate docs or the Cargo registry source for the exact version in `Cargo.lock`. Pumpkin's main branch can expose a
different API. Never assume that a host method or event field exists.

## Yielding and locks

The plugin is single-threaded Wasm, but other callbacks can run while a host call or a filesystem operation is in
progress. That includes calls without `.await`, such as `schedule_delayed_task` and redb reads. Therefore:

- **Release `Mutex` guards first.** Take what you need out of the lock in its own statement or block, then call the host.
- **Revalidate afterwards.** The player may have left, the block may have changed, or a newer task may have replaced
  yours. Existing patterns:

| Pattern | Example |
| --- | --- |
| Generation counter: ignore a task that has been superseded | `ability_lifecycle_service.rs`, `bossbar_scheduler.rs` |
| Merge with whatever was cached while loading | `storage/mod.rs`, `storage/cache.rs` |
| Claim an item before awaiting, release it in `Drop` | `BlockClaimGuard` in `tree_feller.rs` |
| Compare with the current value before writing | `wear_player_armor` in `axes/armor.rs` |

Reconnecting gives a player a new entity ID under the same UUID. To check that a `Player` is still the same session,
compare both (`is_same_online_player` in `forging/window.rs`).

## Scheduling

Use `schedule_repeating_task` for periodic work and `schedule_delayed_task` for a deadline. One second is 20 ticks.

## Events

- `EventRef::get()` reads the event and `set(data)` writes it back. Edits only take effect in handlers registered with
  `blocking = true`.
- The host waits for blocking and non-blocking handlers alike. All `BlockBreakEvent` handlers therefore finish before
  the matching `BlockDropItemEvent` fires.
- `BlockDropItemEvent` does not identify the break that caused it.
- `EntityDamageByEntityEvent::cause` is the host's `Debug` output, which `attact_event.rs` matches as text. Recheck it
  when upgrading Pumpkin.
- Inventory click and close events do not identify the window beyond its screen type.

## Worlds, items and inventories

- There is no compare-and-swap for blocks or slots. To change several slots together, use a single `set_all_items`.
- Use `world.set_block_state`, not the method on `chunk`, which skips neighbour updates and client notifications.
- Component reads return overrides only. An unmodified tool has no `MaxDamage`, so fall back to the vanilla value.
- Play sounds with `play_custom_sound` and a name. The host traps on every `play_sound` enum value.
- Attribute modifiers are saved with the player. Give each effect its own ID, and remove stale ones on join.

## Deliberate choices

These look like candidates for a simpler API, but the simpler API behaves differently:

- `axes/armor.rs` computes durability itself. `Player::damage_item_in_slot` would also apply Unbreaking and the vanilla
  break events.
- `unarmed/disarm.rs` writes to storage slots `9..36` directly. `give_item` fills the hotbar first, which would hand the
  item straight back; it is only the last resort against losing the item.
