# Active Abilities

Active abilities are manually triggered boosts. Higher skill levels increase their duration and shorten their cooldown.

| Ability | Skill | How to Activate |
| --- | --- | --- |
| [Super Breaker](/skills/mining#super-breaker) | Mining | Right-click air while holding a pickaxe |
| [Berserk](/skills/unarmed#berserk) | Unarmed | Right-click air with an empty hand |
| [Tree Feller](/skills/woodcutting#tree-feller) | Woodcutting | Right-click air while holding an axe |
| [Green Terra](/skills/herbalism#active-ability-green-terra) | Herbalism | Right-click air while holding a hoe |
| [Giga Drill Breaker](/skills/excavation#active-ability-giga-drill-breaker) | Excavation | Right-click air while holding a shovel |

Notifications appear on screen when an ability activates and when it wears off. By default, every active ability unlocks at parent skill **Lv. 10** (trying to activate it earlier displays the required level on screen).

::: warning Berserk may currently fail to trigger
Right-clicking air with an empty hand may currently not be received by the server.
:::

## Duration

**Duration = Base Duration × Skill Level ÷ 3**

The base duration is 4 seconds for Super Breaker and Giga Drill Breaker, and 5 seconds for Berserk, Tree Feller, and Green Terra.

## Cooldown

**Cooldown = 120s − 0.9s × Skill Level**, with a minimum of 30 seconds.

The cooldown starts when the ability is activated. Trying to activate an ability on cooldown displays the remaining wait time.

| Skill Level | Super Breaker & Giga Drill Breaker Duration | Berserk, Tree Feller & Green Terra Duration | Cooldown |
| ---: | ---: | ---: | ---: |
| 10 | ~13.3s | ~16.7s | 111s |
| 20 | ~26.7s | ~33.3s | 102s |
| 30 | 40s | 50s | 93s |
| 40 | ~53.3s | ~66.7s | 84s |
| 46 | ~61.3s | ~76.7s | 78.6s |
| 53 | ~70.7s | Toggle Mode | 72.3s |

## Toggle Mode

Once an ability's duration exceeds its cooldown, it switches to **Toggle Mode**: activate once to turn it on, activate again to turn it off, with no duration limit and no cooldown. It turns off automatically when you leave the server.

| Ability | Level for Toggle Mode |
| --- | ---: |
| Super Breaker | Mining Lv. 54 |
| Giga Drill Breaker | Excavation Lv. 54 |
| Berserk | Unarmed Lv. 47 |
| Tree Feller | Woodcutting Lv. 47 |
| Green Terra | Herbalism Lv. 47 |

## Configurable Options

Each active ability is configured under `[abilities.super_breaker]`, `[abilities.berserk]`, `[abilities.tree_feller]`, `[abilities.green_terra]`, and `[abilities.giga_drill_breaker]` in `abilities.toml`. Restart the server for changes to take effect.

| Option | Super Breaker | Giga Drill Breaker | Berserk | Tree Feller | Green Terra | Description |
| --- | --- | --- | --- | --- | --- | --- |
| `parent_skill` | `"mining"` | `"excavation"` | `"unarmed"` | `"woodcutting"` | `"herbalism"` | Skill whose level scales duration and cooldown |
| `unlock_level` | `10` | `10` | `10` | `10` | `10` | Minimum parent skill level required to unlock the ability (at least `1`) |
| `base_cooldown` | `120.0` | `120.0` | `120.0` | `120.0` | `120.0` | Base cooldown (seconds) |
| `cooldown_per_level` | `0.9` | `0.9` | `0.9` | `0.9` | `0.9` | Cooldown reduction per level (seconds) |
| `min_cooldown` | `30.0` | `30.0` | `30.0` | `30.0` | `30.0` | Minimum cooldown (seconds), cannot exceed `base_cooldown` |
| `base_duration` | `4.0` | `4.0` | `5.0` | `5.0` | `5.0` | Base duration (seconds), must be greater than 0 |
