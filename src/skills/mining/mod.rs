pub(crate) mod drop_multiplier_service;
mod effects;
pub(crate) mod placed_ore_tracker;

use std::sync::Arc;

use pumpkin_plugin_api::Result;

use super::skill_manager::{SkillManager, SkillType};

pub(crate) use effects::MiningEffects;

pub(crate) fn register(effects: Arc<MiningEffects>) -> Result<()> {
    SkillManager::set_level_change_handler(Arc::new(move |player, skill, level| {
        if skill == SkillType::Mining {
            effects.apply_speed_for_level(player, level);
        }
    }))
}
