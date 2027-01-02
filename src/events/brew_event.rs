use std::ops::Range;
use std::sync::Arc;

use pumpkin_plugin_api::block_entity::BlockEntityType;
use pumpkin_plugin_api::events::{BrewEvent, EventHandler, EventPriority, EventRef};
use pumpkin_plugin_api::{Context, Server};

use crate::skills::alchemy::INGREDIENT_SLOT;
use crate::skills::alchemy::recipes::{self, PotionContainer};
use crate::skills::block_owner_tracker::BREWING_STANDS;
use crate::skills::skill_manager::{SkillManager, SkillType, to_pumpkin_uuid};
use crate::state::PluginState;
use crate::vanilla_key;

const BOTTLE_SLOTS: Range<u32> = 0..3;

pub(crate) fn register(context: &Context, state: Arc<PluginState>) {
    context.register_event_handler(BrewComplete { state }, EventPriority::Normal, false);
}

struct BrewComplete {
    state: Arc<PluginState>,
}

impl EventHandler<BrewEvent> for BrewComplete {
    async fn handle(&self, server: Server, event: EventRef<'_, BrewEvent>) {
        let Ok(data) = event.get() else {
            return;
        };
        if data.cancelled {
            return;
        }
        let candidates = BREWING_STANDS.candidates_at(data.block_pos);
        if candidates.is_empty() {
            return;
        }

        for (world_name, owner_uuid) in candidates {
            let Some(world) = server.get_world_by_name(&world_name) else {
                continue;
            };
            let Some(BlockEntityType::BrewingStandBlockEntity(stand)) =
                world.get_block_entity(data.block_pos)
            else {
                BREWING_STANDS.clear_owner(&world_name, data.block_pos);
                continue;
            };
            if stand.get_brew_time() != 0 || (stand.get_fuel() as u8) != data.fuel_level {
                continue;
            }

            let container = stand.get_container();
            let Some(ingredient_stack) = container.get_stack(INGREDIENT_SLOT) else {
                continue;
            };
            let ingredient_key = ingredient_stack.get_registry_key().await;
            let Some(ingredient_name) = vanilla_key(&ingredient_key) else {
                continue;
            };
            if !recipes::is_vanilla_ingredient(ingredient_name) {
                continue;
            }
            let ingredient_count = ingredient_stack.get_count().await;

            let mut brewed_bottles = 0u8;
            let mut total_exp = 0u32;
            for slot in BOTTLE_SLOTS {
                let Some(stack) = container.get_stack(slot) else {
                    continue;
                };
                let item_key = stack.get_registry_key().await;
                let Some(potion_container) = PotionContainer::from_item_key(&item_key) else {
                    continue;
                };
                let Ok(Some(nbt)) = stack.to_nbt().await else {
                    continue;
                };
                let Some(potion) = recipes::potion_from_nbt(&nbt) else {
                    continue;
                };
                if let Some(stage) = recipes::brew_stage(potion_container, potion, ingredient_name)
                {
                    brewed_bottles += 1;
                    total_exp = total_exp.saturating_add(self.state.alchemy.xp_for_stage(stage));
                }
            }

            if brewed_bottles == 0 {
                continue;
            }

            if ingredient_count <= 1 {
                BREWING_STANDS.clear_owner(&world_name, data.block_pos);
            } else {
                BREWING_STANDS.touch_owner(&world_name, data.block_pos);
            }

            if total_exp > 0
                && let Some(player) = server.get_player_by_uuid(to_pumpkin_uuid(owner_uuid))
                && let Err(error) = SkillManager::add_exp(&player, SkillType::Alchemy, total_exp)
            {
                tracing::error!(
                    ingredient = %ingredient_key,
                    %error,
                    "Failed to add alchemy experience"
                );
            }
            break;
        }
    }
}
