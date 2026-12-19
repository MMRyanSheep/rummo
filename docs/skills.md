# Skills

Skill progress is handled by `src/skills/skill_manager.rs`. Each skill's passive effects live in `src/skills/<skill>/`.
To add one, follow [guides/add-skill.md](guides/add-skill.md).

## Skill manager

`SkillType` lists the skills. Its `id()` is stored in the database and must never be renamed or reused.

`SkillManager` is a global with associated functions:

| Function | Effect |
| --- | --- |
| `add_exp` | Adds experience and carries any surplus over to the next levels |
| `set_exp` | Replaces progress within the current level; a surplus still levels up |
| `set_level`, `add_level` | Change the level, keeping as much progress as the new level allows |
| `get_skill` | Returns a `SkillInfo` |

Every change goes through `update_skill`, which updates the storage cache and the boss bar. If the level changed, it then
runs the level-change handler and the announcement.

There is **one** level-change handler. `mining::register` uses it to refresh the mining speed bonus, so a second skill
that needs it has to extend that dispatch.

## Levelling

`experience.rs` holds the maths and `config/experience.toml` the settings.

- Levels start at 1. `experience` is progress **within the current level**, not a lifetime total.
- The next level costs `round(multiplier * level^exponent + base)` using the values in `[Exponential_Values]`.
- At `max_level` experience keeps accumulating, and `required_experience` is `None`.

## Announcements

`announcement.rs` broadcasts milestone levels set in `config/announcements.toml`. One change announces only the highest
milestone it crossed, and lowering a level announces nothing. Each recipient sees their own language unless the config
overrides the message.

## Passive effects

Balance numbers are constants at the top of each file, or in the config named here. The code is authoritative: the wiki
may lag behind.

| Skill | Trained by | Effects | Code |
| --- | --- | --- | --- |
| Mining | Breaking blocks in `mining_experience.toml` | Mining efficiency (`mining.toml`); double or triple ore drops | `mining/effects.rs`, `mining/drop_multiplier_service.rs` |
| Woodcutting | Breaking blocks in `woodcutting_experience.toml` | None; parent skill of Tree Feller | [abilities.md](abilities.md) |
| Herbalism | Breaking or harvesting plants and mature crops in `herbalism_experience.toml` | None | `herbalism/mod.rs` |
| Axes | Melee damage with an axe | Critical hits; wear on a player's armor | `axes/effects.rs`, `axes/armor.rs` |
| Swords | Melee damage with a sword | Bonus damage; counter and rupture (`swords.toml`) | `swords/` |
| Maces | Melee and smash damage with a mace (capped at 100 damage; excludes self-hits and armor stands) | Cripple (Slowness) and Crush (flat bonus damage with PvP multiplier) (`maces.toml`) | `maces/` |
| Spears | Melee and spear damage with a spear (capped at 100 damage; excludes self-hits and armor stands) | None | `spears/mod.rs` |
| Unarmed | Melee damage with an empty hand | Bonus damage; disarming players | `unarmed/effects.rs`, `unarmed/disarm.rs` |
| Acrobatics | Taking fall damage | Less fall damage; dodging attacks and projectiles | `acrobatics/mod.rs` |
| Forging | Repairing tools in the forging window | Stronger repairs; rare enchantment upgrades | [forging.md](forging.md) |
| Alchemy | Brewing vanilla potions in a brewing stand (`alchemy.toml`) | Catalysis brewing speed bonus (`alchemy.toml`) | `alchemy/` |

Behaviour that is not obvious from the code of a single file:

- **Placed ores** give no experience and no multiplied drops for 15 minutes. `placed_ore_tracker.rs` keeps the records in
  memory only, so they are lost on reload. It has its own list of ores: update it when adding an ore to
  `mining_experience.toml`. Other mining blocks are not tracked.
- **Counter** is rolled for the defender, for hits by players and mobs alike. Reflected damage is dealt as Thorns, which
  has no attacker and so cannot be countered again.
- **Rupture** ticks every game tick, refreshes instead of stacking, and never takes a player below 1 health.
- **Cripple** skips targets that already have Slowness and currently passes full attack strength (`1.0`) because `pumpkin-plugin-api` does not yet expose player attack cooldown progress.
- **Dodging** only applies to the damage types in `is_dodgeable`. Damage such as `/kill` or the void must always land.
- **Brewing stands** track the last player who manually placed a vanilla ingredient into slot 3 (`alchemy/stand_tracker.rs`). Ownership is kept in memory only (30-minute TTL, refreshed while ingredients remain) and cleared when the last ingredient is consumed or the stand is broken. Both Alchemy XP (`BrewEvent`) and Catalysis speed bonuses (`BrewingStartEvent`) require that tracked owner to be online.
