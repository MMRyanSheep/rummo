use std::sync::Arc;

use pumpkin_plugin_api::events::{EventHandler, EventPriority, EventRef, InventoryCloseEvent};
use pumpkin_plugin_api::{Context, Screen, Server};

use crate::skills::block_owner_tracker::{BREWING_STANDS, FURNACES};
use crate::state::PluginState;

pub(crate) fn register(context: &Context, state: Arc<PluginState>) {
    context.register_event_handler(InventoryClose { state }, EventPriority::Normal, false);
}

struct InventoryClose {
    state: Arc<PluginState>,
}

impl EventHandler<InventoryCloseEvent> for InventoryClose {
    async fn handle(&self, server: Server, event: EventRef<'_, InventoryCloseEvent>) {
        let has_stands = BREWING_STANDS.has_open();
        let has_furnaces = FURNACES.has_open();
        let has_forging = self.state.forging_sessions.has_active();
        let has_salvage = self.state.salvage_sessions.has_active();
        if !has_stands && !has_furnaces && !has_forging && !has_salvage {
            return;
        }
        let Ok(data) = event.get() else {
            return;
        };
        if has_stands {
            BREWING_STANDS.clear_open(&data.player);
        }
        if has_furnaces {
            FURNACES.clear_open(&data.player);
        }
        if data.window_type == Some(Screen::Generic9x3) {
            if has_forging {
                self.state
                    .forging_sessions
                    .close_for_player(&server, &data.player)
                    .await;
            }
            if has_salvage {
                self.state
                    .salvage_sessions
                    .close_for_player(&server, &data.player)
                    .await;
            }
        }
    }
}
