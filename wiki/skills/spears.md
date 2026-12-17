# Spears

Attack living entities with a spear to gain Spears XP. Currently only XP gain and level progression are implemented; passive effects and active abilities are not yet available.

## XP Gain

Attacking a living entity with any vanilla spear (wooden, stone, copper, iron, golden, diamond, or netherite) awards Spears XP:

- **Standard melee attacks**: require a spear in the main hand.
- **Spear attacks (`spear`)**: trigger when holding a spear in either the main hand or off-hand.

XP is based on [Combat XP](/guide/getting-started#combat-xp) with a per-hit damage cap of `100` before PvE scaling, then multiplied by **5×**:

- **Against players (PvP)**: `floor(min(damage, 100)) × 5`, up to **500 XP** per hit.
- **Against mobs (PvE)**: `floor(min(damage, 100) × 0.5) × 5`, up to **250 XP** per hit.

Restrictions:

- Self-hits, non-living entities, and Armor Stands award no XP.
- Attacks negated by [Swords Counter Attack](/skills/swords#counter-attack) award no XP.

## Configurable Options

Spears has no dedicated config file. See [Getting Started](/guide/getting-started#configurable-options) for experience curve and boss bar settings.
