use pumpkin_plugin_api::events::{BlockPlaceEvent, EventHandler, EventPriority, EventRef};
use pumpkin_plugin_api::{Context, Server};

use crate::skills::mining::placed_ore_tracker;

pub(crate) fn register(context: &Context) {
    context.register_event_handler(BlockPlace, EventPriority::Normal, false);
}

struct BlockPlace;

impl EventHandler<BlockPlaceEvent> for BlockPlace {
    async fn handle(&self, _server: Server, event: EventRef<'_, BlockPlaceEvent>) {
        let Ok(data) = event.get() else {
            return;
        };
        if data.cancelled || !data.can_build {
            return;
        }
        placed_ore_tracker::record_placement(&data.player, &data.block_placed, data.block_pos);
    }
}
