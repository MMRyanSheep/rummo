# Mining

Break blocks listed in the [Mining XP Table](/skills/mining-experience) to gain Mining XP. Ores grant much more XP than ordinary stone.

Ores placed by a player give no XP and cannot trigger multiplied drops if mined within 15 minutes.

## Mining Efficiency

When using a suitable tool, each Mining level adds 0.1 mining efficiency (applying to the same attribute as the Efficiency enchantment). For example, level 50 grants +5 efficiency.

## Double & Triple Drops

Mining **ores** has a chance to yield double or triple drops. See the [Ores](/skills/mining-experience#ores) section of the XP table for eligible blocks.

| Mining Level | Normal Drop | Double | Triple |
| ---: | ---: | ---: | ---: |
| 1 | 96% | 3% | 1% |
| 10 | 60% | 30% | 10% |
| 25 | 0% | 75% | 25% |
| 50 | 0% | 50% | 50% |
| 100+ | 0% | 0% | 100% |

Each level adds +1% triple-drop chance and +3% double-drop chance; triple drops take priority.

## Super Breaker

[Active ability](/guide/abilities). **Right-click air while holding a pickaxe** to massively boost mining efficiency (+444) while active.

Any vanilla pickaxe works: wooden, stone, copper, iron, golden, diamond, or netherite. Higher Mining levels increase duration and shorten cooldown, entering Toggle Mode at level 54 — see [Active Abilities](/guide/abilities#duration).

## Configurable Options

| File | Option | Default | Description |
| --- | --- | --- | --- |
| `mining.toml` | `speed_bonus_per_level` | `0.1` | Mining efficiency added per level; non-negative, `0` disables |
| `mining_experience.toml` | `block_id = xp` | See [XP Table](/skills/mining-experience) | Unlisted or `0` blocks give no XP |
| `abilities.toml` | `[abilities.super_breaker]` | See [Active Abilities](/guide/abilities#configurable-options) | Cooldown and duration settings for Super Breaker |

Multiplied drop chances and Super Breaker's efficiency bonus are not configurable.
