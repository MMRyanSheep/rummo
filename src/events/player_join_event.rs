use std::sync::Arc;

use pumpkin_plugin_api::events::{EventHandler, EventPriority, EventRef, PlayerJoinEvent};
use pumpkin_plugin_api::{Context, Server};

use crate::abilities::mining::super_breaker;
use crate::abilities::unarmed::berserk;
use crate::skills::forging::ForgingSessions;
use crate::skills::mining::MiningEffects;
use crate::skills::skill_manager::SkillManager;
use crate::ui::bossbar_manager::BossBarManager;

pub(crate) fn register(
    context: &Context,
    mining_effects: Arc<MiningEffects>,
    boss_bars: Arc<BossBarManager>,
    forging_sessions: Arc<ForgingSessions>,
) {
    context.register_event_handler(
        PlayerJoin {
            mining_effects,
            boss_bars,
            forging_sessions,
        },
        EventPriority::Highest,
        true,
    );
}

struct PlayerJoin {
    mining_effects: Arc<MiningEffects>,
    boss_bars: Arc<BossBarManager>,
    forging_sessions: Arc<ForgingSessions>,
}

impl EventHandler<PlayerJoinEvent> for PlayerJoin {
    async fn handle(&self, server: Server, event: EventRef<'_, PlayerJoinEvent>) {
        let Ok(data) = event.get() else {
            return;
        };
        // Cancellation suppresses the join message, not the player's session.
        let player = &data.player;
        super::player_index::track(player);
        if let Err(error) = SkillManager::on_player_join(player) {
            tracing::error!(%error, "Failed to load player skills on join");
        }
        self.boss_bars.add_player(player);
        self.mining_effects.apply_speed(player);
        berserk::remove_stale_speed_modifier(player);
        super_breaker::remove_stale_speed_modifier(player);
        self.forging_sessions.on_player_join(&server, player).await;
    }
}
