use std::sync::Arc;

use pumpkin_plugin_api::events::{
    EventData, EventHandler, EventPriority, InventoryClickEvent, InventoryCloseEvent,
};
use pumpkin_plugin_api::{Context, Result, Screen, Server};

use crate::skills::forging::ForgingSessions;
use crate::skills::forging::window::should_cancel_click;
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
        if self.sessions.is_open(player_uuid(&data.player))
            && should_cancel_click(data.raw_slot, data.click_type)
        {
            data.cancelled = true;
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
