# Active abilities

Abilities are activated by right-clicking air. The held item selects the ability: a pickaxe for Super Breaker, an axe for
Tree Feller, an empty hand for Berserk. To add one, follow [guides/add-ability.md](guides/add-ability.md).

## Files

Under `src/abilities/`:

| File | Responsibility |
| --- | --- |
| `ability_manager.rs` | `AbilityId` and its name keys |
| `ability_definition.rs` | One ability's settings, and the duration and cooldown maths |
| `ability_registry.rs` | Loads `abilities.toml`; abilities missing from the file use the bundled definition |
| `active_ability_manager.rs` | Activation, the expiration heap, toggled abilities, `is_active` |
| `ability_lifecycle_service.rs` | One scheduled wakeup for the next expiration |
| `cooldown_manager.rs` | Cooldowns, in memory only |
| `mining/`, `unarmed/`, `woodcutting/` | The effects |

## Timed and toggle mode

Duration and cooldown both depend on the level of the ability's `parent_skill`:

- Duration is `base_duration * level / 3`.
- Cooldown is `base_cooldown - cooldown_per_level * level`, but at least `min_cooldown`.

Once the duration exceeds the cooldown, the ability switches from **timed** to **toggle** mode. `toggle_level` is
precomputed when the config loads.

| | Timed | Toggle |
| --- | --- | --- |
| Starts | Activation, if not on cooldown | Activation, with no cooldown |
| Ends | When the heap entry expires | Next activation, or when the player leaves |

`activate` always lets a player switch off a toggled ability first, even if their level has dropped since. If the skill
level cannot be read, it falls back to a timed run with the base values. `unlock_level` is read but not enforced yet.

## Expiration

`AbilityLifecycleService` schedules a single delayed task for the earliest expiration, replacing it only if an earlier
one appears. A generation number makes superseded tasks harmless.

A player who is offline at expiration gets no deactivation, so a saved attribute modifier would stay on them. The join
handler removes it with `remove_stale_speed_modifier`.

## Effects

- **Super Breaker** adds a large mining efficiency modifier.
- **Berserk** adds a break speed modifier and multiplies unarmed damage. While it is active, sneaking and right-clicking
  a brick block with an empty hand cracks it (`block_cracker.rs`).
- **Tree Feller** fells the connected tree when a log is broken with an axe.

### Tree Feller

`try_fell_tree` in `woodcutting/tree_feller.rs` works in two phases:

1. **Plan.** Search outward from the broken log for wood of the same species, within a bounded box and up to
   `MAX_FELL_BLOCKS`. It does nothing unless it also finds matching natural leaves or a nether canopy, which protects
   buildings. Block states are classified through a table built once in `initialize`.
2. **Remove.** Claim each position, check that it is unchanged, replace it with air (or water if it was waterlogged) and
   count the drop.

Drops are added to the original `BlockDropItemEvent`, through a guard that still publishes them if the loop is
interrupted. When the break yields no drops, the break handler fells the tree instead and discards them. Only the block
that the player broke gives experience.
