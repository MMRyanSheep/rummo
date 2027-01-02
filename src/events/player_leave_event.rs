use std::sync::Arc;

use pumpkin_plugin_api::events::{EventHandler, EventPriority, EventRef, PlayerLeaveEvent};
use pumpkin_plugin_api::{Context, Server};

use crate::runtime_state;
use crate::state::PluginState;

pub(crate) fn register(context: &Context, state: Arc<PluginState>) {
    context.register_event_handler(PlayerLeave { state }, EventPriority::Highest, false);
}

struct PlayerLeave {
    state: Arc<PluginState>,
}

impl EventHandler<PlayerLeaveEvent> for PlayerLeave {
    async fn handle(&self, _server: Server, event: EventRef<'_, PlayerLeaveEvent>) {
        let Ok(data) = event.get() else {
            return;
        };
        runtime_state::on_player_leave(&self.state, &data.player).await;
    }
}
