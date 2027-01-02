use std::sync::Arc;

use pumpkin_plugin_api::events::{EventHandler, EventPriority, EventRef, FurnaceSmeltEvent};
use pumpkin_plugin_api::{Context, Server};

use crate::skills::block_owner_tracker::FURNACES;
use crate::skills::skill_manager::{ChildSkillType, SkillManager, to_pumpkin_uuid};
use crate::skills::smelting::{FurnaceEntity, INPUT_SLOT, second_smelt};
use crate::state::PluginState;

pub(crate) fn register(context: &Context, state: Arc<PluginState>) {
    context.register_event_handler(FurnaceSmelt { state }, EventPriority::Normal, false);
}

struct FurnaceSmelt {
    state: Arc<PluginState>,
}

impl EventHandler<FurnaceSmeltEvent> for FurnaceSmelt {
    async fn handle(&self, server: Server, event: EventRef<'_, FurnaceSmeltEvent>) {
        if !FURNACES.has_owners() {
            return;
        }
        let Ok(data) = event.get() else {
            return;
        };
        if data.cancelled {
            return;
        }
        let candidates = FURNACES.candidates_at(data.block_pos);
        if candidates.is_empty() {
            return;
        }

        for (world_name, owner_uuid) in candidates {
            let Some(world) = server.get_world_by_name(&world_name) else {
                continue;
            };
            let Some(furnace) = FurnaceEntity::from_world(&world, data.block_pos) else {
                FURNACES.clear_owner(&world_name, data.block_pos);
                continue;
            };
            if !furnace.is_burning() || furnace.get_cooking_time_spent() != 0 {
                continue;
            }
            let container = furnace.get_container();
            if !container
                .get_inventory()
                .all_slots_by_id(&data.source_item)
                .contains(&INPUT_SLOT)
            {
                continue;
            }

            FURNACES.touch_owner(&world_name, data.block_pos);

            if server
                .get_player_by_uuid(to_pumpkin_uuid(owner_uuid))
                .is_none()
            {
                break;
            }

            let level =
                match SkillManager::get_child_level_by_uuid(owner_uuid, ChildSkillType::Smelting) {
                    Ok(level) => level,
                    Err(error) => {
                        tracing::error!(%error, "Failed to read smelting level for Second Smelt");
                        break;
                    }
                };

            if second_smelt::roll(&self.state.smelting.second_smelt, level) {
                second_smelt::grant_bonus_output(
                    &world,
                    &container,
                    data.block_pos,
                    &data.result_item,
                )
                .await;
            }
            break;
        }
    }
}
