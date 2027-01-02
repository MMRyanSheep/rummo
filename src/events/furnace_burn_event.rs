use std::sync::Arc;

use pumpkin_plugin_api::events::{EventHandler, EventPriority, EventRef, FurnaceBurnEvent};
use pumpkin_plugin_api::{Context, Server};

use crate::skills::block_owner_tracker::FURNACES;
use crate::skills::skill_manager::{ChildSkillType, SkillManager, to_pumpkin_uuid};
use crate::skills::smelting::{FUEL_SLOT, FurnaceEntity, fuel_efficiency};
use crate::state::PluginState;

pub(crate) fn register(context: &Context, state: Arc<PluginState>) {
    context.register_event_handler(FurnaceBurn { state }, EventPriority::Normal, true);
}

struct FurnaceBurn {
    state: Arc<PluginState>,
}

impl EventHandler<FurnaceBurnEvent> for FurnaceBurn {
    async fn handle(&self, server: Server, event: EventRef<'_, FurnaceBurnEvent>) {
        if !FURNACES.has_owners() {
            return;
        }
        let Ok(mut data) = event.get() else {
            return;
        };
        if data.cancelled || data.burn_time == 0 {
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
            if furnace.is_burning() {
                continue;
            }
            if !furnace
                .get_container()
                .get_inventory()
                .all_slots_by_id(&data.fuel_item)
                .contains(&FUEL_SLOT)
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

            let level = match SkillManager::get_child_level_by_uuid(
                owner_uuid,
                ChildSkillType::Smelting,
            ) {
                Ok(level) => level,
                Err(error) => {
                    tracing::error!(%error, "Failed to read smelting level for Fuel Efficiency");
                    break;
                }
            };

            let adjusted = fuel_efficiency::adjusted_burn_time(
                &self.state.smelting.fuel_efficiency,
                level,
                data.burn_time,
            );
            if adjusted != data.burn_time {
                data.burn_time = adjusted;
                if let Err(error) = event.set(data) {
                    tracing::error!(%error, "Failed to update furnace burn event for Fuel Efficiency");
                }
            }
            break;
        }
    }
}
