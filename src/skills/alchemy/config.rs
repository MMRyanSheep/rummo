use std::path::Path;

use pumpkin_plugin_api::Result;
use serde::Deserialize;

use super::recipes::PotionStage;
use crate::config;

const DEFAULT_CONFIG: &str = include_str!("../../../config/alchemy.toml");

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct AlchemyConfig {
    pub(crate) experience: AlchemyExperienceConfig,
    pub(crate) catalysis: CatalysisConfig,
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

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct CatalysisConfig {
    pub(crate) unlock_level: u32,
    pub(crate) max_level: u32,
    pub(crate) min_speed: f64,
    pub(crate) max_speed: f64,
}

impl Default for CatalysisConfig {
    fn default() -> Self {
        Self {
            unlock_level: 10,
            max_level: 100,
            min_speed: 1.0,
            max_speed: 4.0,
        }
    }
}

impl AlchemyConfig {
    pub(crate) fn load(path: &Path) -> Result<Self> {
        config::load(path, DEFAULT_CONFIG, |config: Self| {
            config.validate()?;
            Ok(config)
        })
    }

    pub(crate) const fn xp_for_stage(self, stage: PotionStage) -> u32 {
        match stage {
            PotionStage::One => self.experience.stage_1,
            PotionStage::Two => self.experience.stage_2,
            PotionStage::Three => self.experience.stage_3,
            PotionStage::Four => self.experience.stage_4,
        }
    }

    fn validate(&self) -> std::result::Result<(), String> {
        let CatalysisConfig {
            unlock_level,
            max_level,
            min_speed,
            max_speed,
        } = self.catalysis;
        if unlock_level == 0 {
            return Err("catalysis.unlock_level of at least 1".into());
        }
        if max_level < unlock_level {
            return Err("catalysis.max_level of at least catalysis.unlock_level".into());
        }
        if !min_speed.is_finite() || min_speed < 1.0 {
            return Err("a finite catalysis.min_speed of at least 1.0".into());
        }
        if !max_speed.is_finite() || max_speed < min_speed {
            return Err("a finite catalysis.max_speed of at least catalysis.min_speed".into());
        }
        Ok(())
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
        assert!(config.validate().is_ok());
        assert_eq!(config, AlchemyConfig::default());
        assert_eq!(config.xp_for_stage(PotionStage::One), 666);
        assert_eq!(config.xp_for_stage(PotionStage::Two), 1111);
        assert_eq!(config.xp_for_stage(PotionStage::Three), 1750);
        assert_eq!(config.xp_for_stage(PotionStage::Four), 2250);
    }

    #[test]
    fn fills_missing_sections_and_fields_from_defaults() {
        let config: AlchemyConfig = toml::from_str("[experience]\nstage_1 = 0\n").unwrap();
        assert!(config.validate().is_ok());
        assert_eq!(config.xp_for_stage(PotionStage::One), 0);
        assert_eq!(config.xp_for_stage(PotionStage::Two), 1111);
        assert_eq!(config.xp_for_stage(PotionStage::Three), 1750);
        assert_eq!(config.xp_for_stage(PotionStage::Four), 2250);
        assert_eq!(config.catalysis, CatalysisConfig::default());

        let partial: AlchemyConfig = toml::from_str("[catalysis]\nmax_speed = 3.0\n").unwrap();
        assert!(partial.validate().is_ok());
        assert_eq!(partial.experience, AlchemyExperienceConfig::default());
        assert_eq!(partial.catalysis.unlock_level, 10);
        assert_eq!(partial.catalysis.max_level, 100);
        assert_eq!(partial.catalysis.min_speed, 1.0);
        assert_eq!(partial.catalysis.max_speed, 3.0);
    }

    #[test]
    fn rejects_invalid_catalysis_values() {
        for contents in [
            "[catalysis]\nunlock_level = 0",
            "[catalysis]\nunlock_level = 20\nmax_level = 10",
            "[catalysis]\nmin_speed = 0.5",
            "[catalysis]\nmin_speed = nan",
            "[catalysis]\nmin_speed = inf",
            "[catalysis]\nmin_speed = 2.0\nmax_speed = 1.5",
            "[catalysis]\nmax_speed = nan",
            "[catalysis]\nmax_speed = inf",
        ] {
            let config: AlchemyConfig = toml::from_str(contents).unwrap();
            assert!(config.validate().is_err(), "{contents}");
        }
    }

    #[test]
    fn overwrites_invalid_alchemy_config_file_with_defaults() {
        let timestamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
        let path = std::env::temp_dir().join(format!(
            "rummo-alchemy-{}-{}.toml",
            std::process::id(),
            timestamp.as_nanos()
        ));

        fs::write(&path, "[catalysis]\nmax_speed = 0.5\n").unwrap();
        let config = AlchemyConfig::load(&path).unwrap();
        assert_eq!(config, AlchemyConfig::default());
        assert_eq!(fs::read_to_string(&path).unwrap(), DEFAULT_CONFIG);

        fs::remove_file(path.with_added_extension("bak")).unwrap();
        fs::remove_file(&path).unwrap();
    }
}
