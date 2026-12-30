use pumpkin_plugin_api::events::{EventHandler, EventPriority, EventRef, ProjectileLaunchEvent};
use pumpkin_plugin_api::{Context, Server};

use super::player_index;
use crate::skills::crossbows::shot_tracker;
use crate::skills::skill_manager::from_pumpkin_uuid;

pub(crate) fn register(context: &Context) {
    context.register_event_handler(ProjectileLaunch, EventPriority::Highest, true);
}

struct ProjectileLaunch;

impl EventHandler<ProjectileLaunchEvent> for ProjectileLaunch {
    async fn handle(&self, server: Server, event: EventRef<'_, ProjectileLaunchEvent>) {
        if !shot_tracker::has_pending() {
            return;
        }
        let Ok(data) = event.get() else {
            return;
        };
        if data.cancelled {
            return;
        }
        let Some(shooter_id) = data.shooter_id else {
            return;
        };
        let Some((shooter, shooter_uuid)) = player_index::get_player_with_uuid(&server, shooter_id)
        else {
            return;
        };
        let launch_pos = shooter.get_position();
        let world_uuid = from_pumpkin_uuid(shooter.get_world().get_uuid());
        shot_tracker::bind_projectile_uuid(data.entity_id, shooter_uuid, launch_pos, world_uuid);
    }
}
