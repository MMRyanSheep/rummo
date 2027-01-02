use std::sync::Arc;

use pumpkin_plugin_api::events::{EventHandler, EventPriority, EventRef, FurnaceExtractEvent};
use pumpkin_plugin_api::{Context, Server};

use crate::skills::skill_manager::{ChildSkillType, SkillManager, player_uuid};
use crate::skills::smelting::understanding_the_art;
use crate::state::PluginState;

pub(crate) fn register(context: &Context, state: Arc<PluginState>) {
    context.register_event_handler(FurnaceExtract { state }, EventPriority::Normal, true);
}

struct FurnaceExtract {
    state: Arc<PluginState>,
}

// FIXME(pumpkin-upstream): Pumpkin 0.3.0 hardcodes `exp_gained = 0.0` (and
// `block_pos = (0, 0, 0)`) in `FurnaceExtractEvent` and ignores `event.set()`, so
// Smelting's Understanding the Art bonus XP does not take effect in-game until
// upstream populates real `exp_gained` and applies mutations from `event.set()`.
impl EventHandler<FurnaceExtractEvent> for FurnaceExtract {
    async fn handle(&self, _server: Server, event: EventRef<'_, FurnaceExtractEvent>) {
        let Ok(mut data) = event.get() else {
            return;
        };
        if data.item_amount == 0 || !data.exp_gained.is_finite() || data.exp_gained <= 0.0 {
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
            &self.state.smelting.understanding_the_art,
            level,
            data.exp_gained,
        );
        if boosted > data.exp_gained {
            data.exp_gained = boosted;
            if let Err(error) = event.set(data) {
                tracing::error!(%error, "Failed to update furnace extract XP for Understanding the Art");
            }
        }
    }
}
