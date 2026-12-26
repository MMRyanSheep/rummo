use pumpkin_plugin_api::events::{EventHandler, EventPriority, EventRef, InventoryOpenEvent};
use pumpkin_plugin_api::{Context, Screen, Server};

use crate::skills::alchemy::stand_tracker;
use crate::skills::smelting::{self, furnace_tracker};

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
            stand_tracker::record_open(&data.player, &data.target_world, pos);
        } else if stand_tracker::has_open_stands() {
            stand_tracker::clear_open(&data.player);
        }

        if smelting::is_furnace_screen(data.window_type)
            && let Some(pos) = data.block_pos
        {
            furnace_tracker::record_open(&data.player, &data.target_world, pos);
        } else if furnace_tracker::has_open_furnaces() {
            furnace_tracker::clear_open(&data.player);
        }
    }
}
