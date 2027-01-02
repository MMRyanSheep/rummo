use pumpkin_plugin_api::events::{EventHandler, EventPriority, EventRef, InventoryOpenEvent};
use pumpkin_plugin_api::{Context, Screen, Server};

use crate::skills::block_owner_tracker::{BREWING_STANDS, FURNACES};
use crate::skills::smelting;

pub(crate) fn register(context: &Context) {
    context.register_event_handler(InventoryOpen, EventPriority::Normal, false);
}

struct InventoryOpen;

impl EventHandler<InventoryOpenEvent> for InventoryOpen {
    async fn handle(&self, _server: Server, event: EventRef<'_, InventoryOpenEvent>) {
        let Ok(data) = event.get() else {
            return;
        };
        if data.cancelled {
            return;
        }
        if data.window_type == Some(Screen::BrewingStand)
            && let Some(pos) = data.block_pos
        {
            BREWING_STANDS.record_open(&data.player, &data.target_world, pos);
        } else if BREWING_STANDS.has_open() {
            BREWING_STANDS.clear_open(&data.player);
        }

        if smelting::is_furnace_screen(data.window_type)
            && let Some(pos) = data.block_pos
        {
            FURNACES.record_open(&data.player, &data.target_world, pos);
        } else if FURNACES.has_open() {
            FURNACES.clear_open(&data.player);
        }
    }
}
