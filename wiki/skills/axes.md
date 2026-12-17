# Axes

Attacking in melee while holding an axe grants Axes XP (see [Combat XP](/guide/getting-started#combat-xp)). Any vanilla axe works.

## Critical Hits

Attacks have a chance to deal critical damage:

- Against players (PvP): damage × 1.5
- Against mobs (PvE): damage × 2

| Axes Level | Critical Hit Chance |
| ---: | ---: |
| 10 | 3.75% |
| 50 | 18.75% |
| 100+ | 37.5% |

Increases by 0.375% per level.

## Armor Impact

When attacking a **player**, you have a chance to deal extra durability damage to every piece of armor they are wearing. Each armor piece loses `Axes Level × 3` durability, starting from level 2. Armor pieces that run out of durability break immediately.

| Axes Level | Trigger Chance | Durability Lost per Piece |
| ---: | ---: | ---: |
| 10 | ~3% | 30 |
| 50 | ~16.1% | 150 |
| 100+ | 32.5% | 300 |

Both trigger chance and durability loss cap at level 100. Armor Impact and Critical Hits are rolled independently.

## Configurable Options

Axes has no dedicated config file. See [Getting Started](/guide/getting-started#configurable-options) for experience curve and boss bar settings.
