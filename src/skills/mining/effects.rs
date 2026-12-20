use std::path::Path;

use pumpkin_plugin_api::{Attribute, AttributeModifier, ModifierOperation, Player, Result};
use serde::Deserialize;

use crate::config;
use crate::skills::skill_manager::{SkillManager, SkillType};

const DEFAULT_CONFIG: &str = include_str!("../../../config/mining.toml");
const SPEED_MODIFIER_ID: &str = "rummo:mining_speed";

#[derive(Deserialize)]
#[serde(default)]
struct MiningConfig {
    speed_bonus_per_level: f64,
}

impl Default for MiningConfig {
    fn default() -> Self {
        Self {
            speed_bonus_per_level: 0.1,
        }
    }
}

pub(crate) struct MiningEffects {
    config: MiningConfig,
}

impl MiningEffects {
    pub(crate) fn load(path: &Path) -> Result<Self> {
        config::load(path, DEFAULT_CONFIG, |config: MiningConfig| {
            if !config.speed_bonus_per_level.is_finite() || config.speed_bonus_per_level < 0.0 {
                return Err("requires a finite, non-negative speed_bonus_per_level".into());
            }
            Ok(Self { config })
        })
    }

    pub(crate) fn speed_bonus(&self, level: u32) -> f64 {
        // The built-in attribute has a maximum value of 1024.
        (f64::from(level) * self.config.speed_bonus_per_level).min(1023.0)
    }

    pub(crate) fn apply_speed_for_uuid(&self, player: &Player, uuid: u128) {
        let level = match SkillManager::get_level_by_uuid(uuid, SkillType::Mining) {
            Ok(level) => level,
            Err(error) => {
                tracing::error!(%error, "Failed to read mining level for speed bonus");
                return;
            }
        };
        self.apply_speed_for_level(player, level);
    }

    pub(crate) fn apply_speed_for_level(&self, player: &Player, level: u32) {
        let Some(living) = player.as_entity().as_living() else {
            return;
        };
        let bonus = self.speed_bonus(level);
        if bonus == 0.0 {
            living.remove_attribute_modifier(Attribute::MiningEfficiency, SPEED_MODIFIER_ID);
        } else {
            living.add_attribute_modifier(
                Attribute::MiningEfficiency,
                &AttributeModifier {
                    id: SPEED_MODIFIER_ID.into(),
                    amount: bonus,
                    operation: ModifierOperation::Add,
                },
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_the_default_mining_speed_bonus() {
        let config: MiningConfig = toml::from_str(DEFAULT_CONFIG).unwrap();
        assert_eq!(config.speed_bonus_per_level, 0.1);
    }

    #[test]
    fn overwrites_invalid_mining_config_file_with_defaults() {
        use std::fs;
        use std::time::{SystemTime, UNIX_EPOCH};

        let timestamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
        let path = std::env::temp_dir().join(format!(
            "rummo-mining-{}-{}.toml",
            std::process::id(),
            timestamp.as_nanos()
        ));

        fs::write(&path, "speed_bonus_per_level = -1.0\n").unwrap();
        let effects = MiningEffects::load(&path).unwrap();
        assert_eq!(effects.config.speed_bonus_per_level, 0.1);
        assert_eq!(fs::read_to_string(&path).unwrap(), DEFAULT_CONFIG);

        fs::remove_file(path.with_added_extension("bak")).unwrap();
        fs::remove_file(&path).unwrap();
    }
}
