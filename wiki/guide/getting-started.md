# Getting Started

Rummo currently adds eleven skills to Minecraft. Mine, chop, harvest, fight, repair, and brew as usual to earn experience and level up — the higher your level, the stronger your effects.

| Skill | How to Gain XP |
| --- | --- |
| [Mining](/skills/mining) | Break blocks listed in the [Mining XP Table](/skills/mining#experience-gain) |
| [Woodcutting](/skills/woodcutting) | Chop logs and other wooden blocks |
| [Herbalism](/skills/herbalism) | Harvest plants and mature crops |
| [Axes](/skills/axes) | Melee attacks with an axe |
| [Swords](/skills/swords) | Melee attacks with a sword |
| [Maces](/skills/maces) | Melee and smash attacks with a mace |
| [Spears](/skills/spears) | Melee and spear attacks with a spear |
| [Unarmed](/skills/unarmed) | Melee attacks with an empty hand |
| [Acrobatics](/skills/acrobatics) | Take fall damage |
| [Forging](/skills/forging) | Repair tools and weapons in the Forging window |
| [Alchemy](/skills/alchemy) | Brew vanilla potions in a Brewing Stand |

There is no need to pick a class or unlock skills — you can train all of them at once.

## Combat XP

For melee hits against players (PvP), the base reward is 1 XP per 1 damage dealt; against other mobs (PvE), the base reward is halved (× 0.5). Both values are rounded down. For example, dealing 5.9 damage grants 5 XP against a player or 2 XP against a mob.

- XP is calculated from the raw damage before Rummo's bonus damage and critical hits.
- Which skill receives XP depends on the attack type and held weapon (spear attacks check both main hand and off-hand). Holding other items grants no combat XP.
- [Maces](/skills/maces) and [Spears](/skills/spears) cap counted damage at 100 per hit before PvE scaling, and exclude self-hits, non-living entities, and Armor Stands; Spears additionally multiplies the resulting XP by 5.
- Ranged attacks such as bows and thrown tridents do not count.
- Attacks negated by [Counter Attack](/skills/swords#counter-attack) award no XP.

::: tip About Numbers
2 points of damage or health equal 1 heart. All figures on this site are default values and may be customized by your server.
:::

## Levelling

Every skill starts at level 1, with a default maximum of level 100. The XP required for the next level is `round(0.1 × level^1.80 + 2000)`, and any surplus XP carries over into subsequent levels.

| Current Level | XP to Next Level | Cumulative XP from Lv. 1 |
| ---: | ---: | ---: |
| 1 | 2,000 | 0 |
| 2 | 2,000 | 2,000 |
| 5 | 2,002 | 8,002 |
| 10 | 2,006 | 18,019 |
| 20 | 2,022 | 38,145 |
| 30 | 2,046 | 58,465 |
| 50 | 2,114 | 99,983 |
| 75 | 2,237 | 154,232 |
| 100 | Max Level | 212,016 |

## Experience Bar

Whenever you gain XP, a boss bar appears at the top of your screen showing the skill name, level, and progress within the current level — for example `Mining Lv.2 — 55 / 2,000 XP`. It hides automatically after 5 seconds with no new XP.

You can check any skill's detailed panel in chat at any time using its [skill command](/guide/commands) (such as `/mining`, `/swords`, or `/alchemy`).

## Language

In-game messages follow your Minecraft client language. English and Simplified Chinese are bundled; unrecognized client languages fall back to English.

## Configurable Options

Server administrators can edit these settings in the plugin's data directory. Restart the server for changes to take effect.

### Levelling Curve (`experience.toml`)

All skills calculate level-up XP using `round(multiplier × level^exponent + base)`. Legacy fields `base_experience`, `experience_per_level`, and `level_multiplier` are no longer supported. If a config file is invalid, the plugin backs it up in the same directory (e.g. `experience.toml.bak`, adding a number suffix if needed) and writes the default config.

| Option | Default | Description |
| --- | --- | --- |
| `max_level` | `100` | Maximum skill level (at least 1) |
| `Exponential_Values.multiplier` | `0.1` | Coefficient for the exponential term (finite float > 0) |
| `Exponential_Values.exponent` | `1.80` | Exponent power (finite float > 0) |
| `Exponential_Values.base` | `2000` | Base XP offset (finite float > 0) |

### Experience Bar (`bossbar.toml`)

| Option | Default | Description |
| --- | --- | --- |
| `color` | `"green"` | One of `pink`, `blue`, `red`, `green`, `yellow`, `purple`, `white` |

### Milestone Announcements (`announcements.toml`)

Broadcasts a server-wide message when a player reaches a milestone level. If a single XP gain crosses multiple milestones, only the highest one is announced.

| Option | Default | Description |
| --- | --- | --- |
| `enabled` | `true` | Whether announcements are enabled |
| `levels` | `[10, 25, 50, 75, 100]` | Milestone levels to announce. Level 1 and levels above `max_level` never trigger |
| `color` | `"gold"` | Text color — a Minecraft color name (such as `gold` or `aqua`) or `#RRGGBB` |
| `message` | `""` | Custom message supporting `{player}`, `{skill}`, `{level}` placeholders and `&` color codes. When empty, each recipient sees `announcement.level_milestone` from `lang/` in their own client language |

### Language (`language.toml` and `lang/`)

| Option | Default | Description |
| --- | --- | --- |
| `default` | `"zh_cn"` | Language used for the console, command descriptions, and unknown client locales |

Edit `en_us.toml` and `zh_cn.toml` in `lang/` to customize messages, or add more locale files. Keep the placeholder names inside `{braces}` unchanged.
