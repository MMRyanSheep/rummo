use pumpkin_plugin_api::events::{EventHandler, EventPriority, EventRef, InventoryDragEvent};
use pumpkin_plugin_api::{Context, Server};

use crate::skills::alchemy::{self, brewing_stand_container, can_accept_ingredient, stand_tracker};
use crate::skills::skill_manager::player_uuid;
use crate::skills::smelting::{self, furnace_tracker};

pub(crate) fn register(context: &Context) {
    context.register_event_handler(InventoryDrag, EventPriority::Normal, false);
}

struct InventoryDrag;

impl EventHandler<InventoryDragEvent> for InventoryDrag {
    async fn handle(&self, server: Server, event: EventRef<'_, InventoryDragEvent>) {
        let has_stands = stand_tracker::has_open_stands();
        let has_furnaces = furnace_tracker::has_open_furnaces();
        if !has_stands && !has_furnaces {
            return;
        }
        let Ok(data) = event.get() else {
            return;
        };
        if data.cancelled {
            return;
        }
        let uuid = player_uuid(&data.player);
        if has_stands && let Some((world_name, pos)) = stand_tracker::get_open_stand_uuid(uuid) {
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
            return;
        }
        if has_furnaces
            && let Some((world_name, pos)) = furnace_tracker::get_open_furnace_uuid(uuid)
        {
            let Some(cursor) = data.player.get_inventory().get_cursor_item() else {
                return;
            };
            if !smelting::is_non_air(&cursor).await {
                return;
            }
            let item_key = cursor.get_registry_key().await;
            let Some(container) = smelting::furnace_container(&server, &world_name, pos) else {
                return;
            };
            if smelting::can_accept_input_or_fuel(&container, &item_key).await {
                furnace_tracker::record_owner_if_open_uuid(uuid, &world_name, pos);
            }
        }
    }
}
