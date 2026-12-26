use std::sync::Arc;

use pumpkin_plugin_api::events::{EventHandler, EventPriority, EventRef, PlayerExpChangeEvent};
use pumpkin_plugin_api::{Context, Server};

use crate::skills::skill_manager::{ChildSkillType, SkillManager, player_uuid};
use crate::skills::smelting::config::SmeltingConfig;
use crate::skills::smelting::{furnace_tracker, understanding_the_art};

pub(crate) fn register(context: &Context, config: Arc<SmeltingConfig>) {
    context.register_event_handler(PlayerExpChange { config }, EventPriority::Normal, true);
}

struct PlayerExpChange {
    config: Arc<SmeltingConfig>,
}

// FIXME(pumpkin-upstream): Workaround for Understanding the Art because Pumpkin
// 0.3.0's `FurnaceExtractEvent` always passes `exp_gained = 0.0` and ignores
// `event.set()`. Remove this handler and apply the multiplier directly in
// `furnace_extract_event.rs` once upstream fixes `FurnaceExtractEvent`.
impl EventHandler<PlayerExpChangeEvent> for PlayerExpChange {
    async fn handle(&self, _server: Server, event: EventRef<'_, PlayerExpChangeEvent>) {
        if !furnace_tracker::has_pending_extracts() {
            return;
        }
        let Ok(mut data) = event.get() else {
            return;
        };
        if data.amount <= 0 {
            return;
        }
        if !furnace_tracker::take_pending_extract(&data.player) {
            return;
        }

        let level = match SkillManager::get_child_level_by_uuid(
            player_uuid(&data.player),
            ChildSkillType::Smelting,
        ) {
            Ok(level) => level,
            Err(error) => {
                tracing::error!(%error, "Failed to read smelting level for Understanding the Art");
                return;
            }
        };

        let boosted = understanding_the_art::boosted_exp(
            &self.config.understanding_the_art,
            level,
            data.amount,
        );
        if boosted != data.amount {
            data.amount = boosted;
            if let Err(error) = event.set(data) {
                tracing::error!(%error, "Failed to update player XP change for Understanding the Art");
            }
        }
    }
}
