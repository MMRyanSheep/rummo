# Add a skill

Background: [skills.md](../skills.md).

1. Add a variant to `SkillType` in `src/skills/skill_manager.rs`, and to `id()`, `from_id()` and `name_key()`. The id is
   stored in the database, so choose it once and never reuse an old one.
2. Add the name under `[skill]` in every file in `config/lang/`.
3. Put passive effects in `src/skills/<skill>/`, modelled on `mining/`, and declare the module in `src/skills/mod.rs`.
   Wire it up in `on_load` if it needs loading or registering.
4. Award experience from an event handler with `SkillManager::add_exp`. Follow [add an event handler](add-event-handler.md)
   and keep each Pumpkin event type in its own file under `src/events/`. Combat skills also need a case in `attack_skill`
   in `attact_event.rs`; other skills join the empty arm of the `match` there.
5. If an effect has to react to level changes, extend the single level-change handler set by `mining::register`.
6. If the skill should have its own command, add it to `SKILL_COMMANDS` in `src/commands.rs`.
7. Add unit tests for the pure logic, such as chances and damage.
8. Add the skill to the table in [skills.md](../skills.md#passive-effects).
