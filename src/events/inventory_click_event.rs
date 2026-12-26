use std::sync::Arc;

use pumpkin_plugin_api::common::ClickType;
use pumpkin_plugin_api::events::{EventHandler, EventPriority, EventRef, InventoryClickEvent};
use pumpkin_plugin_api::{Context, Screen, Server};

use crate::skills::alchemy::{
    self, INGREDIENT_SLOT, brewing_stand_container, can_accept_ingredient, fuel_slot_absorbs,
    stand_tracker,
};
use crate::skills::forging::ForgingSessions;
use crate::skills::forging::window::{
    ClickAction as ForgingClickAction, SessionClickState as ForgingClickState,
    classify_click as classify_forging_click,
};
use crate::skills::salvage::SalvageSessions;
use crate::skills::salvage::window::{
    ClickAction as SalvageClickAction, SessionClickState as SalvageClickState,
    classify_click as classify_salvage_click,
};
use crate::skills::skill_manager::player_uuid;
use crate::skills::smelting::{self, FUEL_SLOT, INPUT_SLOT, furnace_tracker};
use crate::vanilla_key;

const PLAYER_INVENTORY_START_SLOT: i16 = 5;
const OFFHAND_SWAP_BUTTON: i32 = 40;

pub(crate) fn register(
    context: &Context,
    forging_sessions: Arc<ForgingSessions>,
    salvage_sessions: Arc<SalvageSessions>,
) {
    context.register_event_handler(
        MenuInventoryClick {
            forging_sessions,
            salvage_sessions,
        },
        EventPriority::Normal,
        true,
    );
    context.register_event_handler(BrewingInventoryClick, EventPriority::Normal, false);
    context.register_event_handler(FurnaceInventoryClick, EventPriority::Normal, false);
}

struct MenuInventoryClick {
    forging_sessions: Arc<ForgingSessions>,
    salvage_sessions: Arc<SalvageSessions>,
}

impl EventHandler<InventoryClickEvent> for MenuInventoryClick {
    async fn handle(&self, server: Server, event: EventRef<'_, InventoryClickEvent>) {
        let has_forging = self.forging_sessions.has_active();
        let has_salvage = self.salvage_sessions.has_active();
        if !has_forging && !has_salvage {
            return;
        }
        let Ok(mut data) = event.get() else {
            return;
        };
        if data.cancelled || data.window_type != Some(Screen::Generic9x3) {
            return;
        }
        let uuid = player_uuid(&data.player);
        if has_forging {
            match self.forging_sessions.click_state(uuid) {
                ForgingClickState::None => {}
                ForgingClickState::Busy => {
                    data.cancelled = true;
                    if let Err(error) = event.set(data) {
                        tracing::error!(%error, "Failed to cancel forging inventory click");
                    }
                    return;
                }
                ForgingClickState::Interactive => {
                    match classify_forging_click(data.raw_slot, data.click_type) {
                        ForgingClickAction::Allow => {}
                        ForgingClickAction::AllowAndRefresh => {
                            self.forging_sessions.schedule_refresh(uuid);
                        }
                        ForgingClickAction::ShiftFromPlayer => {
                            let Some(clicked) = data.clicked_item.as_ref() else {
                                return;
                            };
                            let key = clicked.get_registry_key().await;
                            if self.forging_sessions.click_state(uuid)
                                != ForgingClickState::Interactive
                            {
                                data.cancelled = true;
                            } else {
                                let item = vanilla_key(&key);
                                if item == Some("air") {
                                    return;
                                }
                                if matches!(
                                    item,
                                    Some(
                                        "gray_stained_glass_pane"
                                            | "green_stained_glass_pane"
                                            | "red_stained_glass_pane"
                                    )
                                ) || !self.forging_sessions.has_empty_input_slot(uuid)
                                {
                                    data.cancelled = true;
                                } else {
                                    self.forging_sessions.schedule_refresh(uuid);
                                }
                            }
                        }
                        ForgingClickAction::TriggerForge => {
                            data.cancelled = true;
                            self.forging_sessions
                                .trigger_forge(&server, &data.player, uuid)
                                .await;
                        }
                        ForgingClickAction::TakeOutput => {
                            let empty_cursor = match data.cursor.as_ref() {
                                Some(stack) => {
                                    vanilla_key(&stack.get_registry_key().await) == Some("air")
                                }
                                None => true,
                            };
                            if empty_cursor
                                && self.forging_sessions.click_state(uuid)
                                    == ForgingClickState::Interactive
                            {
                                self.forging_sessions.schedule_refresh(uuid);
                            } else {
                                data.cancelled = true;
                            }
                        }
                        ForgingClickAction::Cancel => data.cancelled = true,
                    }
                    if data.cancelled
                        && let Err(error) = event.set(data)
                    {
                        tracing::error!(%error, "Failed to cancel forging inventory click");
                    }
                    return;
                }
            }
        }
        if has_salvage {
            match self.salvage_sessions.click_state(uuid) {
                SalvageClickState::None => {}
                SalvageClickState::Busy => {
                    data.cancelled = true;
                    if let Err(error) = event.set(data) {
                        tracing::error!(%error, "Failed to cancel salvage inventory click");
                    }
                }
                SalvageClickState::Interactive => {
                    match classify_salvage_click(data.raw_slot, data.click_type) {
                        SalvageClickAction::Allow => {}
                        SalvageClickAction::AllowAndRefresh => {
                            self.salvage_sessions.schedule_refresh(uuid);
                        }
                        SalvageClickAction::ShiftFromPlayer => {
                            let Some(clicked) = data.clicked_item.as_ref() else {
                                return;
                            };
                            let key = clicked.get_registry_key().await;
                            if self.salvage_sessions.click_state(uuid)
                                != SalvageClickState::Interactive
                            {
                                data.cancelled = true;
                            } else {
                                let item = vanilla_key(&key);
                                if item == Some("air") {
                                    return;
                                }
                                if matches!(
                                    item,
                                    Some(
                                        "gray_stained_glass_pane"
                                            | "green_stained_glass_pane"
                                            | "red_stained_glass_pane"
                                    )
                                ) || !self.salvage_sessions.has_empty_input_slot(uuid)
                                {
                                    data.cancelled = true;
                                } else {
                                    self.salvage_sessions.schedule_refresh(uuid);
                                }
                            }
                        }
                        SalvageClickAction::TriggerSalvage => {
                            data.cancelled = true;
                            self.salvage_sessions
                                .trigger_salvage(&server, &data.player, uuid)
                                .await;
                        }
                        SalvageClickAction::TakeOutput => {
                            let empty_cursor = match data.cursor.as_ref() {
                                Some(stack) => {
                                    vanilla_key(&stack.get_registry_key().await) == Some("air")
                                }
                                None => true,
                            };
                            if empty_cursor
                                && self.salvage_sessions.click_state(uuid)
                                    == SalvageClickState::Interactive
                            {
                                self.salvage_sessions.schedule_refresh(uuid);
                            } else {
                                data.cancelled = true;
                            }
                        }
                        SalvageClickAction::Cancel => data.cancelled = true,
                    }
                    if data.cancelled
                        && let Err(error) = event.set(data)
                    {
                        tracing::error!(%error, "Failed to cancel salvage inventory click");
                    }
                }
            }
        }
    }
}

struct BrewingInventoryClick;

impl EventHandler<InventoryClickEvent> for BrewingInventoryClick {
    async fn handle(&self, server: Server, event: EventRef<'_, InventoryClickEvent>) {
        if !stand_tracker::has_open_stands() {
            return;
        }
        let Ok(data) = event.get() else {
            return;
        };
        if data.cancelled || data.window_type != Some(Screen::BrewingStand) {
            return;
        }
        let uuid = player_uuid(&data.player);
        let Some((world_name, pos)) = stand_tracker::get_open_stand_uuid(uuid) else {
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
            stand_tracker::record_owner_if_open_uuid(uuid, &world_name, pos);
        }
    }
}

struct FurnaceInventoryClick;

impl EventHandler<InventoryClickEvent> for FurnaceInventoryClick {
    async fn handle(&self, server: Server, event: EventRef<'_, InventoryClickEvent>) {
        if !furnace_tracker::has_open_furnaces() {
            return;
        }
        let Ok(data) = event.get() else {
            return;
        };
        if data.cancelled || !smelting::is_furnace_screen(data.window_type) {
            return;
        }
        let uuid = player_uuid(&data.player);
        let Some((world_name, pos)) = furnace_tracker::get_open_furnace_uuid(uuid) else {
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
            furnace_tracker::record_owner_if_open_uuid(uuid, &world_name, pos);
        }
    }
}
