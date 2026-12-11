use pumpkin_plugin_api::events::{BlockPlaceEvent, EventData, EventHandler, EventPriority};
use pumpkin_plugin_api::{Context, Result, Server};

use crate::skills::mining::placed_ore_tracker;

pub(crate) fn register(context: &Context) -> Result<()> {
    context.register_event_handler(BlockPlace, EventPriority::Normal, false)?;
    Ok(())
}

struct BlockPlace;

impl EventHandler<BlockPlaceEvent> for BlockPlace {
    fn handle(
        &self,
        _server: Server,
        data: EventData<BlockPlaceEvent>,
    ) -> EventData<BlockPlaceEvent> {
        if data.cancelled || !data.can_build {
            return data;
        }
        placed_ore_tracker::record_placement(&data.player, &data.block_placed, data.block_pos);
        data
    }
}
