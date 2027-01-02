use std::sync::Arc;

use pumpkin_plugin_api::events::{
    EventHandler, EventPriority, EventRef, InventoryContentsChangeEvent,
};
use pumpkin_plugin_api::{Context, Server};

use crate::state::PluginState;

pub(crate) fn register(context: &Context, state: Arc<PluginState>) {
    context.register_event_handler(
        MenuInventoryContentsChange { state },
        EventPriority::Normal,
        false,
    );
}

struct MenuInventoryContentsChange {
    state: Arc<PluginState>,
}

impl EventHandler<InventoryContentsChangeEvent> for MenuInventoryContentsChange {
    async fn handle(&self, _server: Server, event: EventRef<'_, InventoryContentsChangeEvent>) {
        let forging_window = &self.state.forging_window;
        let salvage_window = &self.state.salvage_window;
        if !forging_window.has_active() && !salvage_window.has_active() {
            return;
        }
        let Ok(data) = event.get() else {
            return;
        };
        if forging_window.owns_view(data.view_id, data.gui_id) {
            forging_window
                .on_contents_changed(data.view_id, &data.slots)
                .await;
            return;
        }
        if salvage_window.owns_view(data.view_id, data.gui_id) {
            salvage_window
                .on_contents_changed(data.view_id, &data.slots)
                .await;
        }
    }
}
