# Maces

Attack living entities with a mace to gain Maces XP and unlock passive combat effects (**Cripple** and **Crush**). Active abilities are not yet available.

## XP Gain

Attacking a living entity while holding a vanilla Mace (`minecraft:mace`) in your main hand awards Maces XP. Both **standard melee attacks** and **mace smash attacks** (`mace_smash`) count.

XP follows [Combat XP](/guide/getting-started#combat-xp) scaling with a per-hit damage cap (calculated before Crush bonus damage):

- **Per-hit damage cap**: `100` damage (applied before PvE scaling).
- **Against players (PvP)**: `floor(min(damage, 100))`, up to **100 XP** per hit.
- **Against mobs (PvE)**: `floor(min(damage, 100) × 0.5)`, up to **50 XP** per hit.

Restrictions:

- Self-hits, non-living entities, and Armor Stands award no XP and do not trigger passive effects.
- Attacks negated by [Swords Counter Attack](/skills/swords#counter-attack) award no XP and do not trigger passive effects.

## Passive Effects

### Cripple

Mace hits have a chance to inflict **Slowness** on living targets that do not already have a Slowness effect:

- **Against players (PvP)**: Slowness II for **1 second** (20 ticks).
- **Against mobs (PvE)**: Slowness III for **1.5 seconds** (30 ticks).

Unlocks at level **5** and grows linearly up to the configured cap (`33%` at level 80 by default):

`chance = min(base_chance + (level - unlock_level) × chance_multiplier, max_chance)`

With defaults (`unlock_level = 5`, `base_chance = 0.10`, `chance_multiplier = 0.0031`, `max_chance = 0.33`):
- Level 5: `10.00%`
- Level 40: `20.85%`
- Level 80+: `33.00%`

### Crush

Mace hits deal flat bonus damage. Against players, the bonus is scaled by `pvp_multiplier` (`0.5×` by default).

Unlocks at level **10** and grows linearly up to the configured cap (`+4.5 HP` PvE / `+2.25 HP` PvP at level 90 by default):

`bonus = min(base_damage + (level - unlock_level) × damage_multiplier, max_damage)`

With defaults (`unlock_level = 10`, `base_damage = 1.5`, `damage_multiplier = 0.0375`, `max_damage = 4.5`, `pvp_multiplier = 0.5`):
- Level 10: `+1.50 HP` (PvE) / `+0.75 HP` (PvP)
- Level 50: `+3.00 HP` (PvE) / `+1.50 HP` (PvP)
- Level 90+: `+4.50 HP` (PvE) / `+2.25 HP` (PvP)

## Configurable Options

`maces.toml` configures both passives:

- `[cripple]`: `unlock_level`, `base_chance`, `chance_multiplier`, `max_chance`, `pvp_duration_ticks`, `pvp_amplifier`, `pve_duration_ticks`, `pve_amplifier`.
- `[crush]`: `unlock_level`, `base_damage`, `damage_multiplier`, `max_damage`, `pvp_multiplier`.

See [Getting Started](/guide/getting-started#configurable-options) for experience curve and boss bar settings.
