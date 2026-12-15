use std::sync::Arc;

use pumpkin_plugin_api::events::{EventHandler, EventPriority, EventRef, PlayerHarvestBlockEvent};
use pumpkin_plugin_api::{Context, Server};

use crate::skills::block_experience::BlockExperienceConfig;
use crate::skills::herbalism;
use crate::skills::mining::placed_ore_tracker;
use crate::skills::skill_manager::{SkillManager, SkillType};

pub(crate) fn register(context: &Context, experience: Arc<BlockExperienceConfig>) {
    context.register_event_handler(
        PlayerHarvestBlock { experience },
        EventPriority::Normal,
        false,
    );
}

struct PlayerHarvestBlock {
    experience: Arc<BlockExperienceConfig>,
}

impl EventHandler<PlayerHarvestBlockEvent> for PlayerHarvestBlock {
    async fn handle(&self, _server: Server, event: EventRef<'_, PlayerHarvestBlockEvent>) {
        let Ok(data) = event.get() else {
            return;
        };
        if data.cancelled {
            return;
        }
        let state = data.player.get_world().get_block_state(data.block_pos);
        let id = placed_ore_tracker::block_id(&state.block_name);
        let Some((SkillType::Herbalism, exp)) = self.experience.get(id) else {
            return;
        };
        if !herbalism::is_harvestable(id, &state.properties) {
            return;
        }
        if let Err(error) = SkillManager::add_exp(&data.player, SkillType::Herbalism, exp) {
            tracing::error!(
                block = %state.block_name,
                %error,
                "Failed to add herbalism experience"
            );
        }
    }
}
