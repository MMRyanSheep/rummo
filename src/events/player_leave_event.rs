use std::sync::Arc;

use pumpkin_plugin_api::events::{EventData, EventHandler, EventPriority, PlayerLeaveEvent};
use pumpkin_plugin_api::{Context, Result, Server};

use crate::abilities::active_ability_manager;
use crate::skills::forging::ForgingSessions;
use crate::skills::skill_manager::SkillManager;
use crate::ui::bossbar_manager::BossBarManager;

pub(crate) fn register(
    context: &Context,
    boss_bars: Arc<BossBarManager>,
    forging_sessions: Arc<ForgingSessions>,
) -> Result<()> {
    context.register_event_handler(
        PlayerLeave {
            boss_bars,
            forging_sessions,
        },
        EventPriority::Highest,
        true,
    )?;
    Ok(())
}

struct PlayerLeave {
    boss_bars: Arc<BossBarManager>,
    forging_sessions: Arc<ForgingSessions>,
}

impl EventHandler<PlayerLeaveEvent> for PlayerLeave {
    fn handle(
        &self,
        _server: Server,
        data: EventData<PlayerLeaveEvent>,
    ) -> EventData<PlayerLeaveEvent> {
        active_ability_manager::on_player_leave(&data.player);
        self.forging_sessions.close_for_player(&data.player);
        self.boss_bars.remove_player(&data.player);
        SkillManager::on_player_leave(&data.player);
        data
    }
}
