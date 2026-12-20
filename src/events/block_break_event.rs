use std::sync::Arc;

use pumpkin_plugin_api::events::{BlockBreakEvent, EventHandler, EventPriority, EventRef};
use pumpkin_plugin_api::{Context, Server};

use crate::abilities::woodcutting::tree_feller;
use crate::skills::alchemy::stand_tracker;
use crate::skills::block_experience::BlockExperienceConfig;
use crate::skills::herbalism;
use crate::skills::mining::placed_ore_tracker;
use crate::skills::skill_manager::{SkillManager, SkillType};

pub(crate) fn register(context: &Context, experience: Arc<BlockExperienceConfig>) {
    context.register_event_handler(BlockBreak { experience }, EventPriority::Normal, false);
}

struct BlockBreak {
    experience: Arc<BlockExperienceConfig>,
}

impl EventHandler<BlockBreakEvent> for BlockBreak {
    async fn handle(&self, _server: Server, event: EventRef<'_, BlockBreakEvent>) {
        let Ok(data) = event.get() else {
            return;
        };
        if data.cancelled {
            return;
        }
        let id = placed_ore_tracker::block_id(&data.block);
        if id == "brewing_stand" && stand_tracker::has_owners() {
            stand_tracker::clear_owner(&data.target_world.get_id(), data.block_pos);
        }
        let Some(player) = data.player.as_ref() else {
            return;
        };
        if let Some((skill, exp)) = self.experience.get(id) {
            match skill {
                SkillType::Woodcutting => {
                    if let Err(error) = SkillManager::add_exp(player, SkillType::Woodcutting, exp) {
                        tracing::error!(
                            block = %data.block,
                            %error,
                            "Failed to add woodcutting experience"
                        );
                    }
                }
                SkillType::Mining => {
                    if placed_ore_tracker::can_gain_experience(
                        &data.target_world,
                        id,
                        data.block_pos,
                    ) && let Err(error) = SkillManager::add_exp(player, SkillType::Mining, exp)
                    {
                        tracing::error!(
                            block = %data.block,
                            %error,
                            "Failed to add mining experience"
                        );
                    }
                }
                SkillType::Herbalism => {
                    let harvestable = if herbalism::minimum_harvest_age(id).is_some() {
                        let state_id = data.target_world.get_block_state_id(data.block_pos);
                        match herbalism::is_mature_crop_state_id(state_id) {
                            Some(mature) => mature,
                            None => {
                                let state = data.target_world.get_block_state(data.block_pos);
                                herbalism::is_harvestable(id, &state.properties)
                            }
                        }
                    } else {
                        true
                    };
                    if harvestable
                        && let Err(error) = SkillManager::add_exp(player, SkillType::Herbalism, exp)
                    {
                        tracing::error!(
                            block = %data.block,
                            %error,
                            "Failed to add herbalism experience"
                        );
                    }
                }
                _ => {}
            }
        }
        // When drops are enabled, fell the tree inside the corresponding drop event.
        if !data.should_drop
            && let Some(kind) = tree_feller::wood_kind_from_block_id(id)
        {
            tree_feller::try_fell_tree(player, &data.target_world, kind, data.block_pos, |_| {})
                .await;
        }
    }
}
