use std::sync::Arc;

use pumpkin_plugin_api::events::{EventHandler, EventPriority, EventRef, PlayerHarvestBlockEvent};
use pumpkin_plugin_api::{Block, Context, Server};

use crate::skills::block_experience::BlockExperienceConfig;
use crate::skills::herbalism;
use crate::skills::skill_manager::{SkillManager, SkillType};

pub(crate) fn register(context: &Context, experience: Arc<BlockExperienceConfig>) {
    let harvest_exp = build_harvest_table(&experience);
    context.register_event_handler(
        PlayerHarvestBlock { harvest_exp },
        EventPriority::Normal,
        false,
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
}

impl EventHandler<PlayerHarvestBlockEvent> for PlayerHarvestBlock {
    async fn handle(&self, _server: Server, event: EventRef<'_, PlayerHarvestBlockEvent>) {
        let Ok(data) = event.get() else {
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
        if exp == 0 {
            return;
        }
        if let Err(error) = SkillManager::add_exp(&data.player, SkillType::Herbalism, exp) {
            tracing::error!(
                state_id,
                %error,
                "Failed to add herbalism experience"
            );
        }
    }
}
