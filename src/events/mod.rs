mod block_break_event;
mod block_drop_item_event;
mod block_place_event;
mod brew_event;
mod brewing_start_event;
mod entity_damage_by_entity_event;
mod entity_damage_event;
mod entity_shoot_bow_event;
mod entity_tame_event;
mod furnace_burn_event;
mod furnace_extract_event;
mod furnace_smelt_event;
mod inventory_click_event;
mod inventory_close_event;
mod inventory_contents_change_event;
mod inventory_drag_event;
mod inventory_open_event;
mod player_harvest_block_event;
pub(crate) mod player_index;
mod player_join_event;
mod player_leave_event;
mod projectile_launch_event;
mod right_click_air_event;
mod right_click_block_event;

use std::sync::Arc;

use pumpkin_plugin_api::Context;

use crate::state::PluginState;

/// Registers every event handler owned by Rummo with the Pumpkin server.
pub(crate) fn register_all(context: &Context, state: &Arc<PluginState>) {
    player_join_event::register(context, Arc::clone(state));
    player_leave_event::register(context, Arc::clone(state));
    block_break_event::register(context, Arc::clone(state));
    player_harvest_block_event::register(context, Arc::clone(state));
    block_place_event::register(context);
    entity_damage_by_entity_event::register(context, Arc::clone(state));
    entity_damage_event::register(context);
    entity_shoot_bow_event::register(context);
    projectile_launch_event::register(context);
    entity_tame_event::register(context, Arc::clone(state));
    // FIXME(pumpkin-upstream): Upstream `BlockDropItemEvent` is unfinished, so
    // features driven by this handler do not take effect in-game yet.
    block_drop_item_event::register(context, Arc::clone(state));
    right_click_air_event::register(context, Arc::clone(state));
    right_click_block_event::register(context, Arc::clone(state));
    inventory_open_event::register(context);
    inventory_close_event::register(context, Arc::clone(state));
    inventory_click_event::register(context, Arc::clone(state));
    inventory_contents_change_event::register(context, Arc::clone(state));
    inventory_drag_event::register(context);
    brew_event::register(context, Arc::clone(state));
    brewing_start_event::register(context, Arc::clone(state));
    furnace_burn_event::register(context, Arc::clone(state));
    furnace_smelt_event::register(context, Arc::clone(state));
    // FIXME(pumpkin-upstream): Upstream `FurnaceExtractEvent` currently passes
    // `exp_gained = 0.0` and ignores `event.set()`, so Understanding the Art
    // does not take effect in-game yet.
    furnace_extract_event::register(context, Arc::clone(state));
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    #[test]
    fn register_all_covers_every_event_handler_module() {
        let events_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/events");
        let mod_source = fs::read_to_string(events_dir.join("mod.rs")).unwrap();
        let mod_code = mod_source
            .split("#[cfg(test)]")
            .next()
            .unwrap_or(&mod_source);

        for entry in fs::read_dir(&events_dir).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().and_then(|ext| ext.to_str()) != Some("rs") {
                continue;
            }
            let Some(stem) = path.file_stem().and_then(|name| name.to_str()) else {
                continue;
            };
            if stem == "mod" {
                continue;
            }
            let source = fs::read_to_string(&path).unwrap();
            let code = source.split("#[cfg(test)]").next().unwrap_or(&source);
            if !code.contains("impl EventHandler<") {
                continue;
            }
            let expected_call = format!("{stem}::register(");
            assert!(
                mod_code.contains(&expected_call),
                "Event handler module `{stem}` is missing `{expected_call}` in src/events/mod.rs"
            );
        }
    }
}
