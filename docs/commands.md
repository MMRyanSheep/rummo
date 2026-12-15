# Commands

All commands are registered in `src/commands.rs`.

| Command | Permission node | Default |
| --- | --- | --- |
| `/rummo`, `/rummo help` | `rummo:command.rummo` | everyone |
| `/mining` | `rummo:commands.mining` | everyone |
| `/rummo setexp <Player> <skill> <exp>` | `rummo:commands.setexp` | OP level 2 |
| `/rummo setlevel <Player> <skill> <level>` | `rummo:commands.setlevel` | OP level 2 |
| `/rummo addexp <Player> <skill> <exp>` | `rummo:commands.addexp` | OP level 2 |
| `/rummo addlevel <Player> <skill> <level>` | `rummo:commands.addlevel` | OP level 2 |

- **Skill commands** such as `/mining` come from `SKILL_COMMANDS`. Add an entry and a permission constant for another
  skill; the help text follows automatically.
- **Staff commands** come from `admin_commands`. Pumpkin attaches a permission node to the root command only, so
  `EditSkill::can_execute` checks the subcommand's node and OP level itself. A new staff subcommand must do the same.
- Staff commands accept exactly one online player.
- Descriptions use the server's default language and replies the sender's. See
  [Translations](configuration.md#translations).
