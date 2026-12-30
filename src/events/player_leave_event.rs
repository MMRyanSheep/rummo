use std::sync::Arc;

use pumpkin_plugin_api::events::{EventHandler, EventPriority, EventRef, PlayerLeaveEvent};
use pumpkin_plugin_api::{Context, Server};

use crate::abilities::active_ability_manager;
use crate::settings::SettingsManager;
use crate::skills::alchemy::stand_tracker;
use crate::skills::archery::shot_tracker as archery_shot_tracker;
use crate::skills::crossbows::shot_tracker as crossbows_shot_tracker;
use crate::skills::forging::ForgingSessions;
use crate::skills::salvage::SalvageSessions;
use crate::skills::skill_manager::{SkillManager, player_uuid};
use crate::skills::smelting::furnace_tracker;
use crate::ui::bossbar_manager::BossBarManager;

pub(crate) fn register(
    context: &Context,
    boss_bars: Arc<BossBarManager>,
    forging_sessions: Arc<ForgingSessions>,
    salvage_sessions: Arc<SalvageSessions>,
) {
    context.register_event_handler(
        PlayerLeave {
            boss_bars,
            forging_sessions,
            salvage_sessions,
        },
        EventPriority::Highest,
        false,
    );
}

struct PlayerLeave {
    boss_bars: Arc<BossBarManager>,
    forging_sessions: Arc<ForgingSessions>,
    salvage_sessions: Arc<SalvageSessions>,
}

impl EventHandler<PlayerLeaveEvent> for PlayerLeave {
    async fn handle(&self, _server: Server, event: EventRef<'_, PlayerLeaveEvent>) {
        let Ok(data) = event.get() else {
            return;
        };
        let player = &data.player;
        let uuid = player_uuid(player);
        let entity_id = player.as_entity().get_id() as i32;
        super::player_index::untrack_ids(entity_id, uuid);
        archery_shot_tracker::clear_player_uuid(uuid);
        crossbows_shot_tracker::clear_player_uuid(uuid);
        stand_tracker::clear_open_uuid(uuid);
        furnace_tracker::clear_open_uuid(uuid);
        furnace_tracker::clear_pending_extract_uuid(uuid);
        active_ability_manager::on_player_leave_uuid(player, uuid);
        self.forging_sessions
            .on_player_leave_uuid(player, uuid)
            .await;
        self.salvage_sessions
            .on_player_leave_uuid(player, uuid)
            .await;
        self.boss_bars.remove_player_uuid(uuid).await;
        SettingsManager::on_player_leave_uuid(uuid);
        SkillManager::on_player_leave_uuid(uuid);
    }
}
