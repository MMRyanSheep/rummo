# Unarmed

Attacking in melee with an empty main hand grants Unarmed XP (see [Combat XP](/guide/getting-started#combat-xp)).

## Bonus Damage

Empty-handed attacks gain a flat +1 bonus damage, plus an additional +0.5 every 5 levels, capping at level 100.

| Unarmed Level | Bonus Damage |
| ---: | ---: |
| 1–4 | +1 |
| 5 | +1.5 |
| 10 | +2 |
| 50 | +6 |
| 100+ | +11 |

## Disarm

Starting at **level 100**, empty-handed attacks against players have a 33% chance to disarm their main-hand item. The item does not drop on the ground — instead, it is moved into their main inventory (outside the hotbar). If their inventory is full, Disarm has no effect.

## Berserk

[Active ability](/guide/abilities). **Right-click air with an empty hand** to activate. While active:

- Block break speed is doubled
- Unarmed damage is multiplied by 1.5× (applied after Bonus Damage)

Higher Unarmed levels increase duration and shorten cooldown, entering Toggle Mode at level 47 — see [Active Abilities](/guide/abilities#duration).

::: warning May currently fail to trigger
Right-clicking air with an empty hand may currently not be received by the server. Because of this, Block Cracker below may also be unavailable.
:::

### Block Cracker

While Berserk is active, **sneak + right-click a block with an empty hand** to turn it into its cracked variant. Works in Survival and Creative modes.

| Original Block | Turns Into |
| --- | --- |
| Stone Bricks | Cracked Stone Bricks |
| Infested Stone Bricks | Infested Cracked Stone Bricks |
| Deepslate Bricks | Cracked Deepslate Bricks |
| Deepslate Tiles | Cracked Deepslate Tiles |
| Polished Blackstone Bricks | Cracked Polished Blackstone Bricks |
| Nether Bricks | Cracked Nether Bricks |

## Configurable Options

| File | Option | Default | Description |
| --- | --- | --- | --- |
| `abilities.toml` | `[abilities.berserk]` | See [Active Abilities](/guide/abilities#configurable-options) | Cooldown and duration settings for Berserk |

Bonus damage, Disarm, Berserk's damage multiplier, and Block Cracker are not configurable.
