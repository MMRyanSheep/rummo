# Commands

All commands are registered in `src/commands.rs`.

| Command | Permission node | Default |
| --- | --- | --- |
| `/rummo`, `/rummo help` | `rummo:command.rummo` | everyone |
| `/mining` | `rummo:commands.mining` | everyone |
| `/woodcutting` | `rummo:commands.woodcutting` | everyone |
| `/herbalism` | `rummo:commands.herbalism` | everyone |
| `/axes` | `rummo:commands.axes` | everyone |
| `/swords` | `rummo:commands.swords` | everyone |
| `/maces` | `rummo:commands.maces` | everyone |
| `/spears` | `rummo:commands.spears` | everyone |
| `/unarmed` | `rummo:commands.unarmed` | everyone |
| `/acrobatics` | `rummo:commands.acrobatics` | everyone |
| `/forging` | `rummo:commands.forging` | everyone |
| `/alchemy` | `rummo:commands.alchemy` | everyone |
| `/rummo setexp <Player> <skill> <exp>` | `rummo:commands.setexp` | OP level 2 |
| `/rummo setlevel <Player> <skill> <level>` | `rummo:commands.setlevel` | OP level 2 |
| `/rummo addexp <Player> <skill> <exp>` | `rummo:commands.addexp` | OP level 2 |
| `/rummo addlevel <Player> <skill> <level>` | `rummo:commands.addlevel` | OP level 2 |

- **Skill commands** (`/<skill>`) come from `SKILL_COMMANDS` and render a multi-section mcMMO-style chat panel (header,
  XP gain, level/XP progress, sub-skills with hover tooltips, and live stats) via `src/ui/skill_panel.rs`. Add an entry
  and a permission constant for another skill; the help text follows automatically.
- **Staff commands** come from `admin_commands`. Pumpkin attaches a permission node to the root command only, so
  `EditSkill::can_execute` checks the subcommand's node and OP level itself. A new staff subcommand must do the same.
- Staff commands accept exactly one online player.
- Descriptions use the server's default language and replies the sender's. See
  [Translations](configuration.md#translations).
