use std::sync::Arc;

use pumpkin_plugin_api::events::{
    EventHandler, EventPriority, EventRef, InventoryClickEvent, InventoryCloseEvent,
};
use pumpkin_plugin_api::{Context, Screen, Server};

use crate::skills::forging::ForgingSessions;
use crate::skills::forging::window::{ClickAction, SessionClickState, classify_click};
use crate::skills::skill_manager::player_uuid;
use crate::vanilla_key;

pub(crate) fn register(context: &Context, sessions: Arc<ForgingSessions>) {
    context.register_event_handler(
        ForgingInventoryClick {
            sessions: Arc::clone(&sessions),
        },
        EventPriority::Normal,
        true,
    );
    context.register_event_handler(
        ForgingInventoryClose { sessions },
        EventPriority::Normal,
        true,
    );
}

struct ForgingInventoryClick {
    sessions: Arc<ForgingSessions>,
}

impl EventHandler<InventoryClickEvent> for ForgingInventoryClick {
    async fn handle(&self, server: Server, event: EventRef<'_, InventoryClickEvent>) {
        let Ok(mut data) = event.get() else {
            return;
        };
        if data.cancelled
            || data.window_type != Some(Screen::Generic9x3)
            || !self.sessions.has_active()
        {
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

struct ForgingInventoryClose {
    sessions: Arc<ForgingSessions>,
}

impl EventHandler<InventoryCloseEvent> for ForgingInventoryClose {
    async fn handle(&self, server: Server, event: EventRef<'_, InventoryCloseEvent>) {
        let Ok(data) = event.get() else {
            return;
        };
        if data.window_type == Some(Screen::Generic9x3) {
            self.sessions.close_for_player(&server, &data.player).await;
        }
    }
}
