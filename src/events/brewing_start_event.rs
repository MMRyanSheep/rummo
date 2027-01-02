use std::sync::Arc;

use pumpkin_plugin_api::events::{BrewingStartEvent, EventHandler, EventPriority, EventRef};
use pumpkin_plugin_api::{Context, Server};

use crate::skills::alchemy::catalysis;
use crate::skills::block_owner_tracker::BREWING_STANDS;
use crate::skills::skill_manager::{SkillManager, SkillType, to_pumpkin_uuid};
use crate::state::PluginState;

pub(crate) fn register(context: &Context, state: Arc<PluginState>) {
    context.register_event_handler(BrewingStart { state }, EventPriority::Normal, true);
}

struct BrewingStart {
    state: Arc<PluginState>,
}

impl EventHandler<BrewingStartEvent> for BrewingStart {
    async fn handle(&self, server: Server, event: EventRef<'_, BrewingStartEvent>) {
        if !BREWING_STANDS.has_owners() {
            return;
        }
        let Ok(mut data) = event.get() else {
            return;
        };
        if data.cancelled || data.brewing_time <= 1 {
            return;
        }
        let Some(owner_uuid) = BREWING_STANDS.owner_at(&data.target_world, data.block_pos) else {
            return;
        };
        if server
            .get_player_by_uuid(to_pumpkin_uuid(owner_uuid))
            .is_none()
        {
            return;
        }
        let level = match SkillManager::get_level_by_uuid(owner_uuid, SkillType::Alchemy) {
            Ok(level) => level,
            Err(error) => {
                tracing::error!(%error, "Failed to read alchemy level for catalysis");
                return;
            }
        };

        let adjusted =
            catalysis::adjusted_brew_time(&self.state.alchemy.catalysis, level, data.brewing_time);
        if adjusted != data.brewing_time {
            data.brewing_time = adjusted;
            if let Err(error) = event.set(data) {
                tracing::error!(%error, "Failed to update brewing start event for catalysis");
            }
        }
    }
}
