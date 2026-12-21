use std::sync::Arc;

use pumpkin_plugin_api::events::{EventHandler, EventPriority, EventRef, InventoryCloseEvent};
use pumpkin_plugin_api::{Context, Screen, Server};

use crate::skills::alchemy::stand_tracker;
use crate::skills::forging::ForgingSessions;
use crate::skills::salvage::SalvageSessions;

pub(crate) fn register(
    context: &Context,
    forging_sessions: Arc<ForgingSessions>,
    salvage_sessions: Arc<SalvageSessions>,
) {
    context.register_event_handler(
        InventoryClose {
            forging_sessions,
            salvage_sessions,
        },
        EventPriority::Normal,
        false,
    );
}

struct InventoryClose {
    forging_sessions: Arc<ForgingSessions>,
    salvage_sessions: Arc<SalvageSessions>,
}

impl EventHandler<InventoryCloseEvent> for InventoryClose {
    async fn handle(&self, server: Server, event: EventRef<'_, InventoryCloseEvent>) {
        let has_stands = stand_tracker::has_open_stands();
        let has_forging = self.forging_sessions.has_active();
        let has_salvage = self.salvage_sessions.has_active();
        if !has_stands && !has_forging && !has_salvage {
            return;
        }
        let Ok(data) = event.get() else {
            return;
        };
        if has_stands {
            stand_tracker::clear_open(&data.player);
        }
        if data.window_type == Some(Screen::Generic9x3) {
            if has_forging {
                self.forging_sessions
                    .close_for_player(&server, &data.player)
                    .await;
            }
            if has_salvage {
                self.salvage_sessions
                    .close_for_player(&server, &data.player)
                    .await;
            }
        }
    }
}
