# Spears

Attack living entities with a spear to gain Spears XP and unlock passive combat effects (**Spear Mastery** and **Momentum**). Active abilities are not yet available.

## XP Gain

Attacking a living entity with any vanilla spear (wooden, stone, copper, iron, golden, diamond, or netherite) awards Spears XP:

- **Standard melee attacks**: require a spear in the main hand.
- **Spear attacks (`spear`)**: trigger when holding a spear in either the main hand or off-hand.

XP is based on [Combat XP](/guide/getting-started#combat-xp) (calculated before Spear Mastery bonus damage) with a per-hit damage cap of `100` before PvE scaling, then multiplied by **5×**:

- **Against players (PvP)**: `floor(min(damage, 100)) × 5`, up to **500 XP** per hit.
- **Against mobs (PvE)**: `floor(min(damage, 100) × 0.5) × 5`, up to **250 XP** per hit.

Restrictions:

- Self-hits, non-living entities, and Armor Stands award no XP and do not trigger passive effects.
- Attacks negated by [Swords Counter Attack](/skills/swords#counter-attack) award no XP and do not trigger passive effects.

## Passive Effects

### Spear Mastery

Spear hits deal flat bonus damage. Against players, the bonus is scaled by `pvp_multiplier` (`0.5×` by default).

Unlocks at level **5** and grows linearly up to the configured cap (`+3.20 HP` PvE / `+1.60 HP` PvP at level 99 by default):

`bonus = min(base_damage + (level - unlock_level) × damage_multiplier, max_damage)`

With defaults (`unlock_level = 5`, `base_damage = 0.4`, `damage_multiplier = 0.03`, `max_damage = 3.2`, `pvp_multiplier = 0.5`):
- Level 5: `+0.40 HP` (PvE) / `+0.20 HP` (PvP)
- Level 50: `+1.75 HP` (PvE) / `+0.88 HP` (PvP)
- Level 99+: `+3.20 HP` (PvE) / `+1.60 HP` (PvP)

### Momentum

Spear hits have a chance to grant **Speed III** to the attacker if they do not already have a Speed effect.

Unlocks at level **1**, with both chance (`5% → 50%`) and duration (`2s → 20s`) growing linearly up to their configured caps at level **91** by default:

- `chance = min(base_chance + (level - unlock_level) × chance_multiplier, max_chance)`
- `duration = min(base_duration_ticks + (level - unlock_level) × duration_multiplier_ticks, max_duration_ticks)`

With defaults (`unlock_level = 1`, `base_chance = 0.05`, `chance_multiplier = 0.005`, `max_chance = 0.50`, `base_duration_ticks = 40`, `duration_multiplier_ticks = 4`, `max_duration_ticks = 400`, `amplifier = 2`):
- Level 1: `5.00%` chance, **2s** (40 ticks)
- Level 51: `30.00%` chance, **12s** (240 ticks)
- Level 91+: `50.00%` chance, **20s** (400 ticks)

## Configurable Options

`spears.toml` configures both passives:

- `[spear_mastery]`: `unlock_level`, `base_damage`, `damage_multiplier`, `max_damage`, `pvp_multiplier`.
- `[momentum]`: `unlock_level`, `base_chance`, `chance_multiplier`, `max_chance`, `base_duration_ticks`, `duration_multiplier_ticks`, `max_duration_ticks`, `amplifier`.

See [Getting Started](/guide/getting-started#configurable-options) for experience curve and boss bar settings.
