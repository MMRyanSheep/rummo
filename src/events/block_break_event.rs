use std::sync::Arc;

use pumpkin_plugin_api::common::Hand;
use pumpkin_plugin_api::events::{BlockBreakEvent, EventHandler, EventPriority, EventRef};
use pumpkin_plugin_api::text::TextComponent;
use pumpkin_plugin_api::{Context, ItemStack, Server};

use crate::abilities::woodcutting::tree_feller;
use crate::i18n;
use crate::skills::alchemy::stand_tracker;
use crate::skills::block_experience::BlockExperienceConfig;
use crate::skills::herbalism::{self, config::HerbalismConfig};
use crate::skills::mining::placed_ore_tracker;
use crate::skills::skill_manager::{SkillManager, SkillType, player_uuid};
use crate::skills::smelting::{self, furnace_tracker};
use crate::skills::swords;

pub(crate) fn register(
    context: &Context,
    experience: Arc<BlockExperienceConfig>,
    herbalism_config: Arc<HerbalismConfig>,
) {
    context.register_event_handler(
        BlockBreak {
            experience,
            herbalism_config,
        },
        EventPriority::Normal,
        false,
    );
}

struct BlockBreak {
    experience: Arc<BlockExperienceConfig>,
    herbalism_config: Arc<HerbalismConfig>,
}

impl EventHandler<BlockBreakEvent> for BlockBreak {
    async fn handle(&self, server: Server, event: EventRef<'_, BlockBreakEvent>) {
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
        if smelting::is_furnace_block_id(id) && furnace_tracker::has_owners() {
            furnace_tracker::clear_owner(&data.target_world.get_id(), data.block_pos);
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
        if data.should_drop
            && herbalism::hylian_luck::matches_enabled_block(&self.herbalism_config.hylian_luck, id)
        {
            match SkillManager::get_level_by_uuid(player_uuid(player), SkillType::Herbalism) {
                Ok(level) if level >= self.herbalism_config.hylian_luck.unlock_level => {
                    if let Some(hand) = player.get_item_in_hand(Hand::Right)
                        && swords::is_sword(&hand.get_registry_key().await)
                        && let Some(drop_key) = herbalism::hylian_luck::roll_bonus_drop(
                            &self.herbalism_config.hylian_luck,
                            id,
                            level,
                        )
                    {
                        data.target_world
                            .drop_stack(data.block_pos, ItemStack::new(drop_key, 1))
                            .await;
                        if server
                            .get_player_by_uuid(player.get_id())
                            .is_some_and(|online| {
                                online.as_entity().get_id() == player.as_entity().get_id()
                            })
                        {
                            let messages = i18n::for_player(player);
                            player.show_actionbar(TextComponent::text(
                                messages.text("herbalism.hylian_luck_found"),
                            ));
                        }
                    }
                }
                Ok(_) => {}
                Err(error) => {
                    tracing::error!(%error, "Failed to read herbalism level for Hylian Luck");
                }
            }
        }
        // FIXME(pumpkin-upstream): Survival-mode Tree Feller (`data.should_drop == true`)
        // is deferred to `BlockDropItemEvent`, which is unfinished upstream, so Tree
        // Feller currently only takes effect when drops are disabled (e.g., Creative mode).
        // When drops are enabled, fell the tree inside the corresponding drop event.
        if !data.should_drop
            && let Some(kind) = tree_feller::wood_kind_from_block_id(id)
        {
            tree_feller::try_fell_tree(player, &data.target_world, kind, data.block_pos, |_| {})
                .await;
        }
    }
}
