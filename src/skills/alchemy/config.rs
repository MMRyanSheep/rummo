use std::path::Path;

use pumpkin_plugin_api::Result;
use serde::Deserialize;

use super::recipes::PotionStage;
use crate::config;

const DEFAULT_CONFIG: &str = include_str!("../../../config/alchemy.toml");

#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(default)]
pub(crate) struct AlchemyConfig {
    pub(crate) experience: AlchemyExperienceConfig,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(default)]
pub(crate) struct AlchemyExperienceConfig {
    pub(crate) stage_1: u32,
    pub(crate) stage_2: u32,
    pub(crate) stage_3: u32,
    pub(crate) stage_4: u32,
}

impl Default for AlchemyExperienceConfig {
    fn default() -> Self {
        Self {
            stage_1: 666,
            stage_2: 1111,
            stage_3: 1750,
            stage_4: 2250,
        }
    }
}

impl AlchemyConfig {
    pub(crate) fn load(path: &Path) -> Result<Self> {
        config::load(path, DEFAULT_CONFIG, |config: Self| Ok(config))
    }

    pub(crate) const fn xp_for_stage(self, stage: PotionStage) -> u32 {
        match stage {
            PotionStage::One => self.experience.stage_1,
            PotionStage::Two => self.experience.stage_2,
            PotionStage::Three => self.experience.stage_3,
            PotionStage::Four => self.experience.stage_4,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;

    #[test]
    fn loads_the_default_alchemy_config() {
        let config: AlchemyConfig = toml::from_str(DEFAULT_CONFIG).unwrap();
        assert_eq!(config.xp_for_stage(PotionStage::One), 666);
        assert_eq!(config.xp_for_stage(PotionStage::Two), 1111);
        assert_eq!(config.xp_for_stage(PotionStage::Three), 1750);
        assert_eq!(config.xp_for_stage(PotionStage::Four), 2250);
    }

    #[test]
    fn fills_missing_experience_stages_from_defaults() {
        let config: AlchemyConfig = toml::from_str("[experience]\nstage_1 = 0\n").unwrap();
        assert_eq!(config.xp_for_stage(PotionStage::One), 0);
        assert_eq!(config.xp_for_stage(PotionStage::Two), 1111);
        assert_eq!(config.xp_for_stage(PotionStage::Three), 1750);
        assert_eq!(config.xp_for_stage(PotionStage::Four), 2250);
    }

    #[test]
    fn overwrites_invalid_alchemy_config_file_with_defaults() {
        let timestamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
        let path = std::env::temp_dir().join(format!(
            "rummo-alchemy-{}-{}.toml",
            std::process::id(),
            timestamp.as_nanos()
        ));

        fs::write(&path, "[experience]\nstage_1 = -5\n").unwrap();
        let config = AlchemyConfig::load(&path).unwrap();
        assert_eq!(config.experience, AlchemyExperienceConfig::default());
        assert_eq!(fs::read_to_string(&path).unwrap(), DEFAULT_CONFIG);

        fs::remove_file(path.with_added_extension("bak")).unwrap();
        fs::remove_file(&path).unwrap();
    }
}
