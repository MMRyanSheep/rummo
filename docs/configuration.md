# Configuration and translations

Defaults live in `config/`, are embedded in the plugin and are written to the plugin data folder on first load. To add a
file, follow [guides/add-config.md](guides/add-config.md).

## Files

| File | Read by |
| --- | --- |
| `abilities.toml` | `src/abilities/ability_registry.rs` |
| `alchemy.toml` | `src/skills/alchemy/config.rs` |
| `announcements.toml` | `src/skills/announcement.rs` |
| `bossbar.toml` | `src/ui/bossbar_manager.rs` |
| `experience.toml` | `src/skills/experience.rs` |
| `language.toml`, `lang/*.toml` | `src/i18n.rs` |
| `maces.toml` | `src/skills/maces/config.rs` |
| `mining.toml` | `src/skills/mining/effects.rs` |
| `mining_experience.toml`, `woodcutting_experience.toml`, `herbalism_experience.toml` | `src/skills/block_experience.rs` |
| `swords.toml` | `src/skills/swords/config.rs` |

Each file's comments document its keys.

## Loading

`config::load` takes the path, the embedded default and a validation closure:

| Situation | Result |
| --- | --- |
| File missing | Write the default and use it |
| Cannot be parsed, not UTF-8, or fails validation | Log an error, save the original as `<name>.toml.bak` (then `.bak.1`, ...), restore the default and use it |
| Any other I/O error | Return an error, which stops the plugin from loading |

A new required key makes every existing file invalid, and the owner's settings are then replaced. Give new keys a default,
with `#[serde(default)]` or by merging the bundled values as `AbilityRegistry` does.

The block experience tables are also checked against each other: a block listed in more than one resets all three files.

## Translations

Player-facing text comes from `config/lang/*.toml`. Nested tables become dotted keys such as `skill.mining`, and `{name}`
marks a placeholder.

| Function | Language |
| --- | --- |
| `i18n::for_player` | The player's client language, or `en_us` if no file matches |
| `i18n::for_sender` | As above for players; the server default for the console |
| `i18n::server_default` | `default` in `language.toml`; used for command descriptions |

Render with `messages.text(key)` or `messages.format(key, &[("name", &value)])`.

- `en_us` is the reference. A key or placeholder that it does not define makes a file invalid.
- `en_us` and `zh_cn` are bundled and must have the same keys and placeholders, which a unit test checks. Invalid
  installed copies are backed up and restored like any config.
- Server owners can add languages as `lang/<locale>.toml`. Missing keys fall back to English, and an invalid file is
  logged and skipped, never overwritten.
