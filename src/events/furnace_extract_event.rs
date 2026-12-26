use pumpkin_plugin_api::events::{EventHandler, EventPriority, EventRef, FurnaceExtractEvent};
use pumpkin_plugin_api::{Context, Server};

use crate::skills::smelting::furnace_tracker;

pub(crate) fn register(context: &Context) {
    context.register_event_handler(FurnaceExtract, EventPriority::Normal, false);
}

struct FurnaceExtract;

impl EventHandler<FurnaceExtractEvent> for FurnaceExtract {
    async fn handle(&self, _server: Server, event: EventRef<'_, FurnaceExtractEvent>) {
        let Ok(data) = event.get() else {
            return;
        };
        if data.item_amount == 0 {
            return;
        }
        // FIXME(pumpkin-upstream): Pumpkin 0.3.0 hardcodes `exp_gained = 0.0` and
        // `block_pos = (0, 0, 0)` in `FurnaceExtractEvent` and discards mutations from
        // `event.set()`. Instead, we record a short-lived pending-extract marker here and
        // scale `amount` in the immediately following `PlayerExpChangeEvent` fired by
        // `FurnaceOutputSlot::on_take_item`. Once upstream populates real `exp_gained`
        // and respects `event.set()` on `FurnaceExtractEvent`, replace this handoff and
        // `player_exp_change_event.rs` with direct mutation here (`blocking = true`).
        furnace_tracker::mark_pending_extract(&data.player);
    }
}
