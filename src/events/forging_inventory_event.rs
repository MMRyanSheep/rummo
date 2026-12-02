use std::sync::Arc;

use pumpkin_plugin_api::events::{
    EventData, EventHandler, EventPriority, InventoryClickEvent, InventoryCloseEvent,
};
use pumpkin_plugin_api::{Context, Item, ItemStackExt, Result, Screen, Server};

use crate::skills::forging::ForgingSessions;
use crate::skills::forging::window::{ClickAction, classify_click};
use crate::skills::skill_manager::player_uuid;

pub(crate) fn register(context: &Context, sessions: Arc<ForgingSessions>) -> Result<()> {
    context.register_event_handler(
        ForgingInventoryClick {
            sessions: Arc::clone(&sessions),
        },
        EventPriority::Normal,
        true,
    )?;
    context.register_event_handler(
        ForgingInventoryClose { sessions },
        EventPriority::Normal,
        false,
    )?;
    Ok(())
}

struct ForgingInventoryClick {
    sessions: Arc<ForgingSessions>,
}

impl EventHandler<InventoryClickEvent> for ForgingInventoryClick {
    fn handle(
        &self,
        _server: Server,
        mut data: EventData<InventoryClickEvent>,
    ) -> EventData<InventoryClickEvent> {
        if data.cancelled
            || data.window_type != Some(Screen::Generic9x3)
            || !self.sessions.has_active()
        {
            return data;
        }
        let uuid = player_uuid(&data.player);
        if !self.sessions.is_open(uuid) {
            return data;
        }
        match classify_click(data.raw_slot, data.click_type) {
            ClickAction::Allow => {}
            ClickAction::AllowAndRefresh => self.sessions.schedule_refresh(uuid),
            ClickAction::ShiftFromPlayer => {
                let Some(clicked) = data.clicked_item.as_ref() else {
                    return data;
                };
                let item = clicked.get_item();
                if item == Some(Item::Air) {
                    return data;
                }
                if matches!(
                    item,
                    Some(
                        Item::GrayStainedGlassPane
                            | Item::GreenStainedGlassPane
                            | Item::RedStainedGlassPane
                    )
                ) || !self.sessions.has_empty_input_slot(uuid)
                {
                    data.cancelled = true;
                } else {
                    self.sessions.schedule_refresh(uuid);
                }
            }
            ClickAction::TriggerForge => {
                data.cancelled = true;
                self.sessions.trigger_forge(&data.player, uuid);
            }
            ClickAction::TakeOutput => {
                let empty_cursor = data
                    .cursor
                    .as_ref()
                    .is_none_or(|stack| stack.get_item() == Some(Item::Air));
                if empty_cursor {
                    self.sessions.schedule_refresh(uuid);
                } else {
                    data.cancelled = true;
                }
            }
            ClickAction::Cancel => data.cancelled = true,
        }
        data
    }
}

struct ForgingInventoryClose {
    sessions: Arc<ForgingSessions>,
}

impl EventHandler<InventoryCloseEvent> for ForgingInventoryClose {
    fn handle(
        &self,
        _server: Server,
        data: EventData<InventoryCloseEvent>,
    ) -> EventData<InventoryCloseEvent> {
        if data.window_type == Some(Screen::Generic9x3) {
            self.sessions.close_for_player(&data.player);
        }
        data
    }
}
