# Maces

Attack living entities with a mace to gain Maces XP. Currently only XP gain and level progression are implemented; passive effects and active abilities are not yet available.

## XP Gain

Attacking a living entity while holding a vanilla Mace (`minecraft:mace`) in your main hand awards Maces XP. Both **standard melee attacks** and **mace smash attacks** (`mace_smash`) count.

XP follows [Combat XP](/guide/getting-started#combat-xp) scaling with a per-hit damage cap:

- **Per-hit damage cap**: `100` damage (applied before PvE scaling).
- **Against players (PvP)**: `floor(min(damage, 100))`, up to **100 XP** per hit.
- **Against mobs (PvE)**: `floor(min(damage, 100) × 0.5)`, up to **50 XP** per hit.

Restrictions:

- Self-hits, non-living entities, and Armor Stands award no XP.
- Attacks negated by [Swords Counter Attack](/skills/swords#counter-attack) award no XP.

## Configurable Options

Maces has no dedicated config file. See [Getting Started](/guide/getting-started#configurable-options) for experience curve and boss bar settings.
