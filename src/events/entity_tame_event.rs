use std::sync::Arc;

use pumpkin_plugin_api::events::{EntityTameEvent, EventHandler, EventPriority, EventRef};
use pumpkin_plugin_api::{Context, Server};

use crate::skills::skill_manager::{SkillManager, SkillType};
use crate::state::PluginState;

pub(crate) fn register(context: &Context, state: Arc<PluginState>) {
    context.register_event_handler(EntityTame { state }, EventPriority::Normal, false);
}

struct EntityTame {
    state: Arc<PluginState>,
}

impl EventHandler<EntityTameEvent> for EntityTame {
    async fn handle(&self, _server: Server, event: EventRef<'_, EntityTameEvent>) {
        let Ok(data) = event.get() else {
            return;
        };
        if data.cancelled {
            return;
        }
        let entity_type = data
            .owner
            .get_world()
            .get_entity_by_id(data.entity_id)
            .map(|entity| entity.get_type());
        let experience = self.state.combat.taming.tame_xp_for_entity(entity_type);
        if experience == 0 {
            return;
        }
        if let Err(error) = SkillManager::add_exp(&data.owner, SkillType::Taming, experience) {
            tracing::error!(
                entity_id = data.entity_id,
                ?entity_type,
                %error,
                "Failed to add taming experience"
            );
        }
    }
}
