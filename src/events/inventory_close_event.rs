use std::sync::Arc;

use pumpkin_plugin_api::events::{EventHandler, EventPriority, EventRef, InventoryCloseEvent};
use pumpkin_plugin_api::{Context, Screen, Server};

use crate::skills::alchemy::stand_tracker;
use crate::skills::forging::ForgingSessions;

pub(crate) fn register(context: &Context, forging_sessions: Arc<ForgingSessions>) {
    context.register_event_handler(
        InventoryClose { forging_sessions },
        EventPriority::Normal,
        true,
    );
}

struct InventoryClose {
    forging_sessions: Arc<ForgingSessions>,
}

impl EventHandler<InventoryCloseEvent> for InventoryClose {
    async fn handle(&self, server: Server, event: EventRef<'_, InventoryCloseEvent>) {
        let Ok(data) = event.get() else {
            return;
        };
        stand_tracker::clear_open(&data.player);
        if data.window_type == Some(Screen::Generic9x3) {
            self.forging_sessions
                .close_for_player(&server, &data.player)
                .await;
        }
    }
}
