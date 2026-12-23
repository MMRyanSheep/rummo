use std::sync::Arc;

use pumpkin_plugin_api::events::{EventHandler, EventPriority, EventRef, PlayerHarvestBlockEvent};
use pumpkin_plugin_api::{Block, Context, Server};

use super::block_drop_item_event::{is_container_item, multiply_stacks};
use crate::skills::block_experience::BlockExperienceConfig;
use crate::skills::herbalism::{self, config::HerbalismConfig};
use crate::skills::mining::drop_multiplier_service::DropMultiplier;
use crate::skills::skill_manager::{SkillManager, SkillType};

pub(crate) fn register(
    context: &Context,
    experience: Arc<BlockExperienceConfig>,
    herbalism_config: Arc<HerbalismConfig>,
) {
    let harvest_exp = build_harvest_table(&experience);
    context.register_event_handler(
        PlayerHarvestBlock {
            harvest_exp,
            herbalism_config,
        },
        EventPriority::Normal,
        true,
    );
}

fn build_harvest_table(experience: &BlockExperienceConfig) -> Box<[u32]> {
    let state_count = Block::total_state_count() as usize;
    let mut table = vec![0u32; state_count];
    for (id, exp) in experience.iter_herbalism() {
        let key = format!("minecraft:{id}");
        let Some(block) = Block::from_name(&key) else {
            continue;
        };
        if herbalism::minimum_harvest_age(id).is_some() {
            for state in block.get_states() {
                if herbalism::is_harvestable(id, &state.get_properties())
                    && let Some(slot) = table.get_mut(usize::from(state.id))
                {
                    *slot = exp;
                }
            }
        } else {
            for state_id in block.state_ids {
                if let Some(slot) = table.get_mut(usize::from(state_id)) {
                    *slot = exp;
                }
            }
        }
    }
    table.into_boxed_slice()
}

struct PlayerHarvestBlock {
    harvest_exp: Box<[u32]>,
    herbalism_config: Arc<HerbalismConfig>,
}

impl EventHandler<PlayerHarvestBlockEvent> for PlayerHarvestBlock {
    async fn handle(&self, _server: Server, event: EventRef<'_, PlayerHarvestBlockEvent>) {
        let Ok(mut data) = event.get() else {
            return;
        };
        if data.cancelled {
            return;
        }
        let state_id = data.player.get_world().get_block_state_id(data.block_pos);
        let exp = self
            .harvest_exp
            .get(usize::from(state_id))
            .copied()
            .unwrap_or(0);
        if exp != 0
            && let Err(error) = SkillManager::add_exp(&data.player, SkillType::Herbalism, exp)
        {
            tracing::error!(
                state_id,
                %error,
                "Failed to add herbalism experience"
            );
        }

        if data.harvested_items.is_empty()
            || !herbalism::double_drops::can_multiply_state_id(state_id)
        {
            return;
        }
        for stack in &data.harvested_items {
            if is_container_item(&stack.get_registry_key().await) {
                return;
            }
        }
        let multiplier = match herbalism::double_drops::roll(
            &self.herbalism_config.double_drops,
            &data.player,
        ) {
            Ok(multiplier) => multiplier,
            Err(error) => {
                tracing::error!(
                    %error,
                    "Failed to calculate herbalism harvest drop multiplier"
                );
                return;
            }
        };
        if multiplier == DropMultiplier::Normal {
            return;
        }
        multiply_stacks(&mut data.harvested_items, multiplier).await;
        if let Err(error) = event.set(data) {
            tracing::error!(%error, "Failed to apply multiplied harvest drops");
        }
    }
}
