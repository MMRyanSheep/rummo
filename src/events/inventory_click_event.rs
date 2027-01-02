use std::sync::Arc;

use pumpkin_plugin_api::common::ClickType;
use pumpkin_plugin_api::events::{EventHandler, EventPriority, EventRef, InventoryClickEvent};
use pumpkin_plugin_api::{Context, Screen, Server};

use crate::skills::alchemy::{
    self, INGREDIENT_SLOT, brewing_stand_container, can_accept_ingredient, fuel_slot_absorbs,
};
use crate::skills::block_owner_tracker::{BREWING_STANDS, FURNACES};
use crate::skills::skill_manager::player_uuid;
use crate::skills::smelting::{self, FUEL_SLOT, INPUT_SLOT};
use crate::state::PluginState;
use crate::ui::chest_window::{
    ACTION_BUTTON_ID, ChestWindow, ChestWindowHandler, is_trigger_click,
};

const PLAYER_INVENTORY_START_SLOT: i16 = 5;
const OFFHAND_SWAP_BUTTON: i32 = 40;

pub(crate) fn register(context: &Context, state: Arc<PluginState>) {
    context.register_event_handler(MenuInventoryClick { state }, EventPriority::Normal, true);
    context.register_event_handler(BrewingInventoryClick, EventPriority::Normal, false);
    context.register_event_handler(FurnaceInventoryClick, EventPriority::Normal, false);
}

struct MenuInventoryClick {
    state: Arc<PluginState>,
}

impl EventHandler<InventoryClickEvent> for MenuInventoryClick {
    async fn handle(&self, _server: Server, event: EventRef<'_, InventoryClickEvent>) {
        let forging_window = &self.state.forging_window;
        let salvage_window = &self.state.salvage_window;
        if !forging_window.has_active() && !salvage_window.has_active() {
            return;
        }
        let Ok(details) = event.inventory_click_details() else {
            return;
        };
        if forging_window.owns_view(details.view_id, details.gui_id) {
            handle_window_click(forging_window, &event, details.view_id, details.button_id).await;
            return;
        }
        if salvage_window.owns_view(details.view_id, details.gui_id) {
            handle_window_click(salvage_window, &event, details.view_id, details.button_id).await;
        }
    }
}

async fn handle_window_click<H: ChestWindowHandler>(
    window: &Arc<ChestWindow<H>>,
    event: &EventRef<'_, InventoryClickEvent>,
    view_id: u64,
    button_id: Option<u32>,
) {
    let busy = window.is_view_busy(view_id);
    if !busy && button_id != Some(ACTION_BUTTON_ID) {
        return;
    }
    let Ok(mut data) = event.get() else {
        return;
    };
    if data.cancelled {
        return;
    }
    data.cancelled = true;
    if !busy && button_id == Some(ACTION_BUTTON_ID) && is_trigger_click(data.click_type) {
        window.trigger_action(view_id, &data.player).await;
    }
    if let Err(error) = event.set(data) {
        tracing::error!(window = H::LAYOUT.name, %error, "Failed to cancel window inventory click");
    }
}

struct BrewingInventoryClick;

impl EventHandler<InventoryClickEvent> for BrewingInventoryClick {
    async fn handle(&self, server: Server, event: EventRef<'_, InventoryClickEvent>) {
        if !BREWING_STANDS.has_open() {
            return;
        }
        let Ok(data) = event.get() else {
            return;
        };
        if data.cancelled || data.window_type != Some(Screen::BrewingStand) {
            return;
        }
        let uuid = player_uuid(&data.player);
        let Some((world_name, pos)) = BREWING_STANDS.get_open_uuid(uuid) else {
            return;
        };

        let placed_ingredient = if data.raw_slot == INGREDIENT_SLOT as i16 {
            match data.click_type {
                ClickType::Left | ClickType::Right => match data.cursor.as_ref() {
                    Some(stack) => alchemy::ingredient_id(stack).await.is_some(),
                    None => false,
                },
                ClickType::NumberKey => {
                    let swapped = if (0..9).contains(&data.hotbar_button) {
                        data.player
                            .get_inventory()
                            .as_inventory()
                            .get_item(data.hotbar_button as u32)
                    } else if data.hotbar_button == OFFHAND_SWAP_BUTTON {
                        data.player.get_inventory().get_off_hand()
                    } else {
                        None
                    };
                    match swapped.as_ref() {
                        Some(stack) => alchemy::ingredient_id(stack).await.is_some(),
                        None => false,
                    }
                }
                _ => false,
            }
        } else if data.raw_slot >= PLAYER_INVENTORY_START_SLOT
            && matches!(
                data.click_type,
                ClickType::ShiftLeft | ClickType::ShiftRight
            )
        {
            if let Some(clicked) = data.clicked_item.as_ref()
                && let Some(item_id) = alchemy::ingredient_id(clicked).await
                && let Some(container) = brewing_stand_container(&server, &world_name, pos)
            {
                let absorbed_by_fuel = item_id == "blaze_powder"
                    && fuel_slot_absorbs(&container, clicked.get_count().await).await;
                !absorbed_by_fuel && can_accept_ingredient(&container, item_id).await
            } else {
                false
            }
        } else {
            false
        };

        if placed_ingredient {
            BREWING_STANDS.record_owner_if_open_uuid(uuid, &world_name, pos);
        }
    }
}

struct FurnaceInventoryClick;

impl EventHandler<InventoryClickEvent> for FurnaceInventoryClick {
    async fn handle(&self, server: Server, event: EventRef<'_, InventoryClickEvent>) {
        if !FURNACES.has_open() {
            return;
        }
        let Ok(data) = event.get() else {
            return;
        };
        if data.cancelled || !smelting::is_furnace_screen(data.window_type) {
            return;
        }
        let uuid = player_uuid(&data.player);
        let Some((world_name, pos)) = FURNACES.get_open_uuid(uuid) else {
            return;
        };

        let placed_item = if data.raw_slot == INPUT_SLOT as i16 || data.raw_slot == FUEL_SLOT as i16
        {
            match data.click_type {
                ClickType::Left | ClickType::Right => match data.cursor.as_ref() {
                    Some(stack) => smelting::is_non_air(stack).await,
                    None => false,
                },
                ClickType::NumberKey => {
                    let swapped = if (0..9).contains(&data.hotbar_button) {
                        data.player
                            .get_inventory()
                            .as_inventory()
                            .get_item(data.hotbar_button as u32)
                    } else if data.hotbar_button == OFFHAND_SWAP_BUTTON {
                        data.player.get_inventory().get_off_hand()
                    } else {
                        None
                    };
                    match swapped.as_ref() {
                        Some(stack) => smelting::is_non_air(stack).await,
                        None => false,
                    }
                }
                _ => false,
            }
        } else if data.raw_slot >= smelting::PLAYER_INVENTORY_START_SLOT
            && matches!(
                data.click_type,
                ClickType::ShiftLeft | ClickType::ShiftRight
            )
        {
            if let Some(clicked) = data.clicked_item.as_ref()
                && smelting::is_non_air(clicked).await
                && let Some(container) = smelting::furnace_container(&server, &world_name, pos)
            {
                let item_key = clicked.get_registry_key().await;
                smelting::can_accept_input_or_fuel(&container, &item_key).await
            } else {
                false
            }
        } else {
            false
        };

        if placed_item {
            FURNACES.record_owner_if_open_uuid(uuid, &world_name, pos);
        }
    }
}
