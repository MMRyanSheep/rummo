use std::sync::Arc;

use pumpkin_plugin_api::events::{EventHandler, EventPriority, EventRef, InventoryCloseEvent};
use pumpkin_plugin_api::{Context, Server};

use crate::skills::block_owner_tracker::{BREWING_STANDS, FURNACES};
use crate::state::PluginState;

pub(crate) fn register(context: &Context, state: Arc<PluginState>) {
    context.register_event_handler(InventoryClose { state }, EventPriority::Normal, false);
}

struct InventoryClose {
    state: Arc<PluginState>,
}

impl EventHandler<InventoryCloseEvent> for InventoryClose {
    async fn handle(&self, _server: Server, event: EventRef<'_, InventoryCloseEvent>) {
        let has_stands = BREWING_STANDS.has_open();
        let has_furnaces = FURNACES.has_open();
        let has_forging = self.state.forging_window.has_active();
        let has_salvage = self.state.salvage_window.has_active();
        if !has_stands && !has_furnaces && !has_forging && !has_salvage {
            return;
        }
        if (has_stands || has_furnaces)
            && let Ok(data) = event.get()
        {
            if has_stands {
                BREWING_STANDS.clear_open(&data.player);
            }
            if has_furnaces {
                FURNACES.clear_open(&data.player);
            }
        }
        // Pumpkin refunds `SlotPolicy::ReturnSlot` items (inputs and outputs) before firing
        // `InventoryCloseEvent`, so we only drop the tracked view handle here.
        if (has_forging || has_salvage)
            && let Ok(details) = event.inventory_close_details()
        {
            if has_forging {
                self.state.forging_window.on_view_closed(details.view_id);
            }
            if has_salvage {
                self.state.salvage_window.on_view_closed(details.view_id);
            }
        }
    }
}
