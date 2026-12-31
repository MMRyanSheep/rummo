# Commands

## Player Commands

| Command | Description |
| --- | --- |
| `/rummo` | Show plugin authors and version |
| `/rummo help` | List commands available to you |
| `/rummo settings` | List your personal settings with clickable `[true]` / `[false]` toggles |
| `/rummo settings <setting>` | Show a setting's description and current value |
| `/rummo settings <setting> <true\|false>` | Change a personal setting (currently `showBossBar`) |
| `/<skill>` | Show your detailed panel for that skill (level, XP, sub-skills, and live stats) |

Available skill commands: `/mining`, `/woodcutting`, `/herbalism`, `/excavation`, `/axes`, `/swords`, `/maces`, `/spears`, `/archery`, `/crossbows`, `/tridents`, `/unarmed`, `/acrobatics`, `/forging`, `/alchemy`, `/taming`, `/salvage`, `/smelting`.

## Admin Commands

Requires OP level 2 or higher and the matching permission node. The target must be a single online player.

| Command | Description |
| --- | --- |
| `/rummo setexp <player> <skill> <exp>` | Set XP within the current level; surplus XP levels up |
| `/rummo addexp <player> <skill> <exp>` | Add skill XP |
| `/rummo setlevel <player> <skill> <level>` | Set skill level (from 1 to `max_level`) |
| `/rummo addlevel <player> <skill> <levels>` | Add skill levels, capped at `max_level` |

Valid `<skill>` IDs:

| ID | Skill |
| --- | --- |
| `mining` | Mining |
| `woodcutting` | Woodcutting |
| `herbalism` | Herbalism |
| `excavation` | Excavation |
| `axes` | Axes |
| `swords` | Swords |
| `maces` | Maces |
| `spears` | Spears |
| `archery` | Archery |
| `crossbows` | Crossbows |
| `tridents` | Tridents |
| `unarmed` | Unarmed |
| `acrobatics` | Acrobatics |
| `forging` | Forging |
| `alchemy` | Alchemy |
| `taming` | Taming |

Changing a level directly preserves XP within the current level; if that XP exceeds the new level's requirement, it is clamped to 1 XP below the next level.
