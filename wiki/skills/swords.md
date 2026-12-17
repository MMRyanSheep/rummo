# Swords

Attacking in melee while holding a sword grants Swords XP (see [Combat XP](/guide/getting-started#combat-xp)). Any vanilla sword works.

## Bonus Damage

High-level sword attacks deal flat bonus melee damage.

| Swords Level | Bonus Damage |
| --- | ---: |
| Below 75 | None |
| 75–99 | +2.5 |
| 100+ | +4 |

## Rupture

Attacking a **player** with a sword has a chance to inflict bleeding for 3 seconds, dealing damage every game tick (1/20 second).

| Swords Level | Trigger Chance | Damage per Tick | Total over 3s |
| ---: | ---: | ---: | ---: |
| 1 | 15% | 0.1 | 6 |
| 10 | ~20.2% | ~0.12 | ~7.2 |
| 45 | ~40.2% | ~0.2 | ~11.9 |
| 90+ | 66% | 0.3 | 18 |

- Subtracts health directly and ignores armor.
- Never kills a player; health will not drop below 1 HP.
- Does not stack. Re-triggering refreshes the duration and keeps the higher damage rate.
- Only damages players in Survival and Adventure modes.

## Counter Attack

When hit by a melee attack from a player or mob while holding a sword in your main hand, you have a chance to **completely negate** the damage. When a counter succeeds, there is also a 50% chance to **reflect** the same damage back to the attacker.

| Swords Level | Counter Chance |
| ---: | ---: |
| 10 | 3% |
| 50 | 15% |
| 100+ | 30% |

## Configurable Options

These settings live in `swords.toml`. Restart the server for changes to take effect.

### Counter Attack `[counter]`

| Option | Default | Description |
| --- | --- | --- |
| `max_chance` | `0.30` | Maximum counter chance (`0.0`–`1.0`), scaling linearly from level 0 |
| `max_level` | `100` | Level at which chance stops scaling (at least 1) |
| `reflect_chance` | `0.5` | Chance to reflect negated damage back to the attacker (`0.0`–`1.0`) |

### Rupture `[rupture]`

| Option | Default | Description |
| --- | --- | --- |
| `max_chance` | `0.66` | Maximum trigger chance (`0.15`–`1.0`); level 1 is fixed at `0.15` |
| `max_damage_per_tick` | `0.3` | Maximum damage per tick (at least `0.1`, which is level 1 damage) |
| `max_level` | `90` | Level at which chance and damage stop scaling (at least 2) |
| `duration_ticks` | `60` | Bleeding duration in ticks (`20` ticks = 1 second; at least 1) |

Bonus damage values and level thresholds are not configurable.
