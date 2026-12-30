use std::path::Path;

use pumpkin_plugin_api::{EntityType, Result};
use serde::Deserialize;

use crate::config;

const DEFAULT_CONFIG: &str = include_str!("../../../config/taming.toml");

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct TamingConfig {
    pub(crate) tame_experience: TameExperienceConfig,
    pub(crate) combat_experience: CombatExperienceConfig,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(default)]
pub(crate) struct TameExperienceConfig {
    pub(crate) wolf: u32,
    pub(crate) cat: u32,
    pub(crate) ocelot: u32,
    pub(crate) parrot: u32,
    pub(crate) horse: u32,
    pub(crate) donkey: u32,
    pub(crate) mule: u32,
    pub(crate) skeleton_horse: u32,
    pub(crate) zombie_horse: u32,
    pub(crate) llama: u32,
    pub(crate) trader_llama: u32,
    pub(crate) camel: u32,
    pub(crate) default: u32,
}

impl Default for TameExperienceConfig {
    fn default() -> Self {
        Self {
            wolf: 250,
            cat: 500,
            ocelot: 500,
            parrot: 500,
            horse: 525,
            donkey: 525,
            mule: 525,
            skeleton_horse: 525,
            zombie_horse: 525,
            llama: 525,
            trader_llama: 525,
            camel: 525,
            default: 250,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct CombatExperienceConfig {
    pub(crate) multiplier: f32,
    pub(crate) max_damage: f32,
}

impl Default for CombatExperienceConfig {
    fn default() -> Self {
        Self {
            multiplier: 1.0,
            max_damage: 100.0,
        }
    }
}

impl TamingConfig {
    pub(crate) fn load(path: &Path) -> Result<Self> {
        config::load(path, DEFAULT_CONFIG, |config: Self| {
            config.validate()?;
            Ok(config)
        })
    }

    pub(crate) const fn tame_xp_for_entity(self, entity_type: Option<EntityType>) -> u32 {
        match entity_type {
            Some(EntityType::Wolf) => self.tame_experience.wolf,
            Some(EntityType::Cat) => self.tame_experience.cat,
            Some(EntityType::Ocelot) => self.tame_experience.ocelot,
            Some(EntityType::Parrot) => self.tame_experience.parrot,
            Some(EntityType::Horse) => self.tame_experience.horse,
            Some(EntityType::Donkey) => self.tame_experience.donkey,
            Some(EntityType::Mule) => self.tame_experience.mule,
            Some(EntityType::SkeletonHorse) => self.tame_experience.skeleton_horse,
            Some(EntityType::ZombieHorse) => self.tame_experience.zombie_horse,
            Some(EntityType::Llama) => self.tame_experience.llama,
            Some(EntityType::TraderLlama) => self.tame_experience.trader_llama,
            Some(EntityType::Camel | EntityType::CamelHusk) => self.tame_experience.camel,
            _ => self.tame_experience.default,
        }
    }

    fn validate(&self) -> std::result::Result<(), String> {
        let CombatExperienceConfig {
            multiplier,
            max_damage,
        } = self.combat_experience;
        if !multiplier.is_finite() || multiplier < 0.0 {
            return Err("a finite non-negative combat_experience.multiplier".into());
        }
        if !max_damage.is_finite() || max_damage < 0.0 {
            return Err("a finite non-negative combat_experience.max_damage".into());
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
    fn loads_the_default_taming_config() {
        let config: TamingConfig = toml::from_str(DEFAULT_CONFIG).unwrap();
        assert!(config.validate().is_ok());
        assert_eq!(config, TamingConfig::default());
        assert_eq!(config.tame_xp_for_entity(Some(EntityType::Wolf)), 250);
        assert_eq!(config.tame_xp_for_entity(Some(EntityType::Cat)), 500);
        assert_eq!(config.tame_xp_for_entity(Some(EntityType::Ocelot)), 500);
        assert_eq!(config.tame_xp_for_entity(Some(EntityType::Parrot)), 500);
        assert_eq!(config.tame_xp_for_entity(Some(EntityType::Horse)), 525);
        assert_eq!(config.tame_xp_for_entity(Some(EntityType::Donkey)), 525);
        assert_eq!(config.tame_xp_for_entity(Some(EntityType::Mule)), 525);
        assert_eq!(
            config.tame_xp_for_entity(Some(EntityType::SkeletonHorse)),
            525
        );
        assert_eq!(
            config.tame_xp_for_entity(Some(EntityType::ZombieHorse)),
            525
        );
        assert_eq!(config.tame_xp_for_entity(Some(EntityType::Llama)), 525);
        assert_eq!(
            config.tame_xp_for_entity(Some(EntityType::TraderLlama)),
            525
        );
        assert_eq!(config.tame_xp_for_entity(Some(EntityType::Camel)), 525);
        assert_eq!(config.tame_xp_for_entity(Some(EntityType::CamelHusk)), 525);
        assert_eq!(config.tame_xp_for_entity(Some(EntityType::Fox)), 250);
        assert_eq!(config.tame_xp_for_entity(None), 250);
    }

    #[test]
    fn fills_missing_sections_and_fields_from_defaults() {
        let config: TamingConfig = toml::from_str("[tame_experience]\nwolf = 0\n").unwrap();
        assert!(config.validate().is_ok());
        assert_eq!(config.tame_xp_for_entity(Some(EntityType::Wolf)), 0);
        assert_eq!(config.tame_xp_for_entity(Some(EntityType::Cat)), 500);
        assert_eq!(config.combat_experience, CombatExperienceConfig::default());

        let partial: TamingConfig =
            toml::from_str("[combat_experience]\nmultiplier = 2.5\n").unwrap();
        assert!(partial.validate().is_ok());
        assert_eq!(partial.tame_experience, TameExperienceConfig::default());
        assert_eq!(partial.combat_experience.multiplier, 2.5);
        assert_eq!(partial.combat_experience.max_damage, 100.0);
    }

    #[test]
    fn rejects_invalid_combat_experience_values() {
        for contents in [
            "[combat_experience]\nmultiplier = -0.5",
            "[combat_experience]\nmultiplier = nan",
            "[combat_experience]\nmultiplier = inf",
            "[combat_experience]\nmax_damage = -1.0",
            "[combat_experience]\nmax_damage = nan",
            "[combat_experience]\nmax_damage = inf",
        ] {
            let config: TamingConfig = toml::from_str(contents).unwrap();
            assert!(config.validate().is_err(), "{contents}");
        }
    }

    #[test]
    fn overwrites_invalid_taming_config_file_with_defaults() {
        let timestamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
        let path = std::env::temp_dir().join(format!(
            "rummo-taming-{}-{}.toml",
            std::process::id(),
            timestamp.as_nanos()
        ));

        fs::write(&path, "[combat_experience]\nmultiplier = -1.0\n").unwrap();
        let config = TamingConfig::load(&path).unwrap();
        assert_eq!(config, TamingConfig::default());
        assert_eq!(fs::read_to_string(&path).unwrap(), DEFAULT_CONFIG);

        fs::remove_file(path.with_added_extension("bak")).unwrap();
        fs::remove_file(&path).unwrap();
    }
}
