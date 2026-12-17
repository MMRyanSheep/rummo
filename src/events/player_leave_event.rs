use std::sync::Arc;

use pumpkin_plugin_api::events::{EventHandler, EventPriority, EventRef, PlayerLeaveEvent};
use pumpkin_plugin_api::{Context, Server};

use crate::abilities::active_ability_manager;
use crate::skills::alchemy::stand_tracker;
use crate::skills::forging::ForgingSessions;
use crate::skills::skill_manager::SkillManager;
use crate::ui::bossbar_manager::BossBarManager;

pub(crate) fn register(
    context: &Context,
    boss_bars: Arc<BossBarManager>,
    forging_sessions: Arc<ForgingSessions>,
) {
    context.register_event_handler(
        PlayerLeave {
            boss_bars,
            forging_sessions,
        },
        EventPriority::Highest,
        true,
    );
}

struct PlayerLeave {
    boss_bars: Arc<BossBarManager>,
    forging_sessions: Arc<ForgingSessions>,
}

impl EventHandler<PlayerLeaveEvent> for PlayerLeave {
    async fn handle(&self, _server: Server, event: EventRef<'_, PlayerLeaveEvent>) {
        let Ok(data) = event.get() else {
            return;
        };
        super::player_index::untrack(&data.player);
        stand_tracker::clear_open(&data.player);
        active_ability_manager::on_player_leave(&data.player);
        self.forging_sessions.on_player_leave(&data.player).await;
        self.boss_bars.remove_player(&data.player).await;
        SkillManager::on_player_leave(&data.player);
    }
}
