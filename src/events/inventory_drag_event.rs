use pumpkin_plugin_api::events::{EventHandler, EventPriority, EventRef, InventoryDragEvent};
use pumpkin_plugin_api::{Context, Server};

use crate::skills::alchemy::{self, brewing_stand_container, can_accept_ingredient, stand_tracker};
use crate::skills::skill_manager::player_uuid;

pub(crate) fn register(context: &Context) {
    context.register_event_handler(InventoryDrag, EventPriority::Normal, false);
}

struct InventoryDrag;

impl EventHandler<InventoryDragEvent> for InventoryDrag {
    async fn handle(&self, server: Server, event: EventRef<'_, InventoryDragEvent>) {
        if !stand_tracker::has_open_stands() {
            return;
        }
        let Ok(data) = event.get() else {
            return;
        };
        if data.cancelled {
            return;
        }
        let uuid = player_uuid(&data.player);
        let Some((world_name, pos)) = stand_tracker::get_open_stand_uuid(uuid) else {
            return;
        };
        let Some(cursor) = data.player.get_inventory().get_cursor_item() else {
            return;
        };
        let Some(item_id) = alchemy::ingredient_id(&cursor).await else {
            return;
        };
        let Some(container) = brewing_stand_container(&server, &world_name, pos) else {
            return;
        };
        if can_accept_ingredient(&container, item_id).await {
            stand_tracker::record_owner_if_open_uuid(uuid, &world_name, pos);
        }
    }
}
