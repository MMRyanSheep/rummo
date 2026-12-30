use pumpkin_plugin_api::events::{EntityShootBowEvent, EventHandler, EventPriority, EventRef};
use pumpkin_plugin_api::{Context, Server};

use super::player_index;
use crate::skills::archery::shot_tracker;

pub(crate) fn register(context: &Context) {
    context.register_event_handler(EntityShootBow, EventPriority::Highest, true);
}

struct EntityShootBow;

impl EventHandler<EntityShootBowEvent> for EntityShootBow {
    async fn handle(&self, server: Server, event: EventRef<'_, EntityShootBowEvent>) {
        let Ok(data) = event.get() else {
            return;
        };
        if data.cancelled {
            return;
        }
        let Some((_, shooter_uuid)) = player_index::get_player_with_uuid(&server, data.entity_id)
        else {
            return;
        };
        shot_tracker::record_shot_uuid(shooter_uuid, &data.weapon_name, data.force);
    }
}
