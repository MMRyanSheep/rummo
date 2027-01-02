use pumpkin_plugin_api::events::{EventHandler, EventPriority, EventRef, InventoryDragEvent};
use pumpkin_plugin_api::{Context, Server};

use crate::skills::alchemy;
use crate::skills::block_owner_tracker::{BREWING_STANDS, FURNACES};
use crate::skills::skill_manager::player_uuid;
use crate::skills::smelting;

pub(crate) fn register(context: &Context) {
    context.register_event_handler(InventoryDrag, EventPriority::Normal, false);
}

struct InventoryDrag;

impl EventHandler<InventoryDragEvent> for InventoryDrag {
    async fn handle(&self, _server: Server, event: EventRef<'_, InventoryDragEvent>) {
        let has_stands = BREWING_STANDS.has_open();
        let has_furnaces = FURNACES.has_open();
        if !has_stands && !has_furnaces {
            return;
        }
        let Ok(data) = event.get() else {
            return;
        };
        if data.cancelled {
            return;
        }
        let Ok(details) = event.inventory_drag_details() else {
            return;
        };
        if details.gui_id.is_some() {
            return;
        }

        let uuid = player_uuid(&data.player);
        if has_stands && let Some((world_name, pos)) = BREWING_STANDS.get_open_uuid(uuid) {
            if let Some(index) = drag_brewing_ingredient_index(&details.raw_slots) {
                let placed = details.new_items.get(index).or(details.old_cursor.as_ref());
                if let Some(stack) = placed
                    && alchemy::ingredient_id(stack).await.is_some()
                {
                    BREWING_STANDS.record_owner_if_open_uuid(uuid, &world_name, pos);
                }
            }
            return;
        }
        if has_furnaces
            && let Some((world_name, pos)) = FURNACES.get_open_uuid(uuid)
            && let Some(index) = drag_furnace_target_index(&details.raw_slots)
        {
            let placed = details.new_items.get(index).or(details.old_cursor.as_ref());
            if let Some(stack) = placed
                && smelting::is_non_air(stack).await
            {
                FURNACES.record_owner_if_open_uuid(uuid, &world_name, pos);
            }
        }
    }
}

fn drag_brewing_ingredient_index(raw_slots: &[u32]) -> Option<usize> {
    raw_slots
        .iter()
        .position(|&slot| slot == alchemy::INGREDIENT_SLOT)
}

fn drag_furnace_target_index(raw_slots: &[u32]) -> Option<usize> {
    raw_slots
        .iter()
        .position(|&slot| slot == smelting::INPUT_SLOT || slot == smelting::FUEL_SLOT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_only_brewing_ingredient_slot_in_drag_targets() {
        assert_eq!(drag_brewing_ingredient_index(&[0, 1, 2, 4, 5, 12]), None);
        assert_eq!(drag_brewing_ingredient_index(&[5, 6, 7]), None);
        assert_eq!(drag_brewing_ingredient_index(&[5, 3, 6]), Some(1));
        assert_eq!(drag_brewing_ingredient_index(&[3]), Some(0));
    }

    #[test]
    fn matches_only_furnace_input_or_fuel_slots_in_drag_targets() {
        assert_eq!(drag_furnace_target_index(&[2, 3, 4, 15]), None);
        assert_eq!(drag_furnace_target_index(&[3, 4, 5]), None);
        assert_eq!(drag_furnace_target_index(&[4, 0, 5]), Some(1));
        assert_eq!(drag_furnace_target_index(&[4, 1, 5]), Some(1));
        assert_eq!(drag_furnace_target_index(&[0, 1]), Some(0));
    }
}
