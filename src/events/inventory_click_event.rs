use std::sync::Arc;

use pumpkin_plugin_api::common::ClickType;
use pumpkin_plugin_api::events::{EventHandler, EventPriority, EventRef, InventoryClickEvent};
use pumpkin_plugin_api::{Context, Screen, Server};

use crate::skills::alchemy::{
    self, INGREDIENT_SLOT, brewing_stand_container, can_accept_ingredient, fuel_slot_absorbs,
    stand_tracker,
};
use crate::skills::forging::ForgingSessions;
use crate::skills::forging::window::{ClickAction, SessionClickState, classify_click};
use crate::skills::skill_manager::player_uuid;
use crate::vanilla_key;

const PLAYER_INVENTORY_START_SLOT: i16 = 5;
const OFFHAND_SWAP_BUTTON: i32 = 40;

pub(crate) fn register(context: &Context, forging_sessions: Arc<ForgingSessions>) {
    context.register_event_handler(
        ForgingInventoryClick {
            sessions: forging_sessions,
        },
        EventPriority::Normal,
        true,
    );
    context.register_event_handler(BrewingInventoryClick, EventPriority::Normal, false);
}

struct ForgingInventoryClick {
    sessions: Arc<ForgingSessions>,
}

impl EventHandler<InventoryClickEvent> for ForgingInventoryClick {
    async fn handle(&self, server: Server, event: EventRef<'_, InventoryClickEvent>) {
        if !self.sessions.has_active() {
            return;
        }
        let Ok(mut data) = event.get() else {
            return;
        };
        if data.cancelled || data.window_type != Some(Screen::Generic9x3) {
            return;
        }
        let uuid = player_uuid(&data.player);
        match self.sessions.click_state(uuid) {
            SessionClickState::None => return,
            SessionClickState::Busy => {
                data.cancelled = true;
                if let Err(error) = event.set(data) {
                    tracing::error!(%error, "Failed to cancel forging inventory click");
                }
                return;
            }
            SessionClickState::Interactive => {}
        }
        match classify_click(data.raw_slot, data.click_type) {
            ClickAction::Allow => {}
            ClickAction::AllowAndRefresh => self.sessions.schedule_refresh(uuid),
            ClickAction::ShiftFromPlayer => {
                let Some(clicked) = data.clicked_item.as_ref() else {
                    return;
                };
                let key = clicked.get_registry_key().await;
                if self.sessions.click_state(uuid) != SessionClickState::Interactive {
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
                    ) || !self.sessions.has_empty_input_slot(uuid)
                    {
                        data.cancelled = true;
                    } else {
                        self.sessions.schedule_refresh(uuid);
                    }
                }
            }
            ClickAction::TriggerForge => {
                data.cancelled = true;
                self.sessions
                    .trigger_forge(&server, &data.player, uuid)
                    .await;
            }
            ClickAction::TakeOutput => {
                let empty_cursor = match data.cursor.as_ref() {
                    Some(stack) => vanilla_key(&stack.get_registry_key().await) == Some("air"),
                    None => true,
                };
                if empty_cursor && self.sessions.click_state(uuid) == SessionClickState::Interactive
                {
                    self.sessions.schedule_refresh(uuid);
                } else {
                    data.cancelled = true;
                }
            }
            ClickAction::Cancel => data.cancelled = true,
        }
        if data.cancelled
            && let Err(error) = event.set(data)
        {
            tracing::error!(%error, "Failed to cancel forging inventory click");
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
