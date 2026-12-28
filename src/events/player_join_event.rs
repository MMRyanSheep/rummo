use std::sync::Arc;

use pumpkin_plugin_api::events::{EventHandler, EventPriority, EventRef, PlayerJoinEvent};
use pumpkin_plugin_api::{Context, Server};

use crate::abilities::excavation::giga_drill_breaker;
use crate::abilities::mining::super_breaker;
use crate::abilities::unarmed::berserk;
use crate::settings::SettingsManager;
use crate::skills::forging::ForgingSessions;
use crate::skills::mining::MiningEffects;
use crate::skills::salvage::SalvageSessions;
use crate::skills::skill_manager::{SkillManager, player_uuid};
use crate::ui::bossbar_manager::BossBarManager;

pub(crate) fn register(
    context: &Context,
    mining_effects: Arc<MiningEffects>,
    boss_bars: Arc<BossBarManager>,
    forging_sessions: Arc<ForgingSessions>,
    salvage_sessions: Arc<SalvageSessions>,
) {
    context.register_event_handler(
        PlayerJoin {
            mining_effects,
            boss_bars,
            forging_sessions,
            salvage_sessions,
        },
        EventPriority::Highest,
        false,
    );
}

struct PlayerJoin {
    mining_effects: Arc<MiningEffects>,
    boss_bars: Arc<BossBarManager>,
    forging_sessions: Arc<ForgingSessions>,
    salvage_sessions: Arc<SalvageSessions>,
}

impl EventHandler<PlayerJoinEvent> for PlayerJoin {
    async fn handle(&self, server: Server, event: EventRef<'_, PlayerJoinEvent>) {
        let Ok(data) = event.get() else {
            return;
        };
        // Cancellation suppresses the join message, not the player's session.
        let player = &data.player;
        let uuid = player_uuid(player);
        let entity_id = player.as_entity().get_id() as i32;
        super::player_index::track_ids(entity_id, uuid);
        if let Err(error) = SkillManager::on_player_join_uuid(uuid) {
            tracing::error!(%error, "Failed to load player skills on join");
        }
        let show_boss_bar = match SettingsManager::on_player_join_uuid(uuid) {
            Ok(settings) => settings.show_boss_bar(),
            Err(error) => {
                tracing::error!(%error, "Failed to load player settings on join");
                true
            }
        };
        self.boss_bars.add_player_uuid(uuid, show_boss_bar);
        self.mining_effects.apply_speed_for_uuid(player, uuid);
        berserk::remove_stale_speed_modifier_for_uuid(player, uuid);
        super_breaker::remove_stale_speed_modifier_for_uuid(player, uuid);
        giga_drill_breaker::remove_stale_speed_modifier_for_uuid(player, uuid);
        self.forging_sessions
            .on_player_join_uuid(&server, player, uuid)
            .await;
        self.salvage_sessions
            .on_player_join_uuid(&server, player, uuid)
            .await;
    }
}
