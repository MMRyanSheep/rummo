# Add an active ability

Background: [abilities.md](../abilities.md).

1. Add a variant to `AbilityId` in `src/abilities/ability_manager.rs`, with its `name_key()`.
2. Define it under `[abilities.<snake_case_id>]` in `config/abilities.toml`. Existing installations pick up the bundled
   definition automatically.
3. Add `name`, `activated` and `expired` under `[ability.<id>]` in every file in `config/lang/`.
4. Put the effect in `src/abilities/<skill>/`, modelled on `unarmed/berserk.rs`. The activation function returns whether
   it succeeded. Give each attribute modifier its own ID.
5. Add the new case to each of these matches:
   - `apply_ability`, `deactivate_ability` and `on_player_leave` in `active_ability_manager.rs`
   - `wake` in `ability_lifecycle_service.rs`
6. If activation needs a living entity, extend the check in `activate` that runs before the cooldown starts.
7. If it uses an attribute modifier, remove a stale one in `player_join_event.rs`.
8. Select it from the held item in `right_click_air_event.rs`.

Keep expiration and cooldown handling in the shared managers. Finally, add the ability to [abilities.md](../abilities.md).
