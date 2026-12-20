use std::path::Path;

use pumpkin_plugin_api::Result;
use serde::Deserialize;

use crate::config;

const DEFAULT_CONFIG: &str = include_str!("../../../config/spears.toml");

const DEFAULT_MOMENTUM_BASE_DURATION_TICKS: u32 = 40;
const DEFAULT_MOMENTUM_DURATION_MULTIPLIER_TICKS: u32 = 4;
const DEFAULT_MOMENTUM_MAX_DURATION_TICKS: u32 = 400;
const DEFAULT_MOMENTUM_AMPLIFIER: u8 = 2;

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct SpearsConfig {
    pub(crate) spear_mastery: SpearMasteryConfig,
    pub(crate) momentum: MomentumConfig,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct SpearMasteryConfig {
    pub(crate) unlock_level: u32,
    pub(crate) base_damage: f32,
    pub(crate) damage_multiplier: f32,
    pub(crate) max_damage: f32,
    pub(crate) pvp_multiplier: f32,
}

impl Default for SpearMasteryConfig {
    fn default() -> Self {
        Self {
            unlock_level: 5,
            base_damage: 0.4,
            damage_multiplier: 0.03,
            max_damage: 3.2,
            pvp_multiplier: 0.5,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct MomentumConfig {
    pub(crate) unlock_level: u32,
    pub(crate) base_chance: f64,
    pub(crate) chance_multiplier: f64,
    pub(crate) max_chance: f64,
    pub(crate) base_duration_ticks: u32,
    pub(crate) duration_multiplier_ticks: u32,
    pub(crate) max_duration_ticks: u32,
    pub(crate) amplifier: u8,
}

impl Default for MomentumConfig {
    fn default() -> Self {
        Self {
            unlock_level: 1,
            base_chance: 0.05,
            chance_multiplier: 0.005,
            max_chance: 0.50,
            base_duration_ticks: DEFAULT_MOMENTUM_BASE_DURATION_TICKS,
            duration_multiplier_ticks: DEFAULT_MOMENTUM_DURATION_MULTIPLIER_TICKS,
            max_duration_ticks: DEFAULT_MOMENTUM_MAX_DURATION_TICKS,
            amplifier: DEFAULT_MOMENTUM_AMPLIFIER,
        }
    }
}

impl SpearsConfig {
    pub(crate) fn load(path: &Path) -> Result<Self> {
        config::load(path, DEFAULT_CONFIG, |config: Self| {
            config.validate()?;
            Ok(config)
        })
    }

    fn validate(&self) -> std::result::Result<(), String> {
        let Self {
            spear_mastery,
            momentum,
        } = self;
        if spear_mastery.unlock_level == 0 {
            return Err("spear_mastery.unlock_level of at least 1".into());
        }
        if !spear_mastery.base_damage.is_finite() || spear_mastery.base_damage < 0.0 {
            return Err("a finite non-negative spear_mastery.base_damage".into());
        }
        if !spear_mastery.damage_multiplier.is_finite() || spear_mastery.damage_multiplier < 0.0 {
            return Err("a finite non-negative spear_mastery.damage_multiplier".into());
        }
        if !spear_mastery.max_damage.is_finite()
            || spear_mastery.max_damage < spear_mastery.base_damage
        {
            return Err(
                "a finite spear_mastery.max_damage of at least spear_mastery.base_damage".into(),
            );
        }
        if !spear_mastery.pvp_multiplier.is_finite() || spear_mastery.pvp_multiplier < 0.0 {
            return Err("a finite non-negative spear_mastery.pvp_multiplier".into());
        }

        if momentum.unlock_level == 0 {
            return Err("momentum.unlock_level of at least 1".into());
        }
        if !(0.0..=1.0).contains(&momentum.base_chance) {
            return Err("momentum.base_chance from 0.0 to 1.0".into());
        }
        if !momentum.chance_multiplier.is_finite() || momentum.chance_multiplier < 0.0 {
            return Err("a finite non-negative momentum.chance_multiplier".into());
        }
        if !(momentum.base_chance..=1.0).contains(&momentum.max_chance) {
            return Err("momentum.max_chance from momentum.base_chance to 1.0".into());
        }
        if momentum.base_duration_ticks == 0 {
            return Err("momentum.base_duration_ticks of at least 1".into());
        }
        if momentum.max_duration_ticks < momentum.base_duration_ticks {
            return Err(
                "momentum.max_duration_ticks of at least momentum.base_duration_ticks".into(),
            );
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
    fn loads_the_default_spears_config() {
        let config: SpearsConfig = toml::from_str(DEFAULT_CONFIG).unwrap();
        assert!(config.validate().is_ok());
        assert_eq!(config, SpearsConfig::default());
    }

    #[test]
    fn fills_missing_fields_from_defaults() {
        let config: SpearsConfig =
            toml::from_str("[spear_mastery]\npvp_multiplier = 0.75\n").unwrap();
        assert!(config.validate().is_ok());
        assert_eq!(config.momentum, MomentumConfig::default());
        assert_eq!(config.spear_mastery.pvp_multiplier, 0.75);
        assert_eq!(config.spear_mastery.unlock_level, 5);
        assert_eq!(config.spear_mastery.base_damage, 0.4);
        assert_eq!(config.spear_mastery.damage_multiplier, 0.03);
        assert_eq!(config.spear_mastery.max_damage, 3.2);
    }

    #[test]
    fn rejects_invalid_spears_config_values() {
        for contents in [
            "[spear_mastery]\nunlock_level = 0",
            "[spear_mastery]\nbase_damage = -0.1",
            "[spear_mastery]\nbase_damage = nan",
            "[spear_mastery]\ndamage_multiplier = -0.01",
            "[spear_mastery]\ndamage_multiplier = inf",
            "[spear_mastery]\nmax_damage = 0.2",
            "[spear_mastery]\npvp_multiplier = -0.1",
            "[spear_mastery]\npvp_multiplier = nan",
            "[momentum]\nunlock_level = 0",
            "[momentum]\nbase_chance = -0.1",
            "[momentum]\nbase_chance = 1.1",
            "[momentum]\nbase_chance = nan",
            "[momentum]\nchance_multiplier = -0.001",
            "[momentum]\nchance_multiplier = inf",
            "[momentum]\nmax_chance = 0.02",
            "[momentum]\nmax_chance = 1.1",
            "[momentum]\nbase_duration_ticks = 0",
            "[momentum]\nmax_duration_ticks = 20",
        ] {
            let config: SpearsConfig = toml::from_str(contents).unwrap();
            assert!(config.validate().is_err(), "{contents}");
        }
    }

    #[test]
    fn overwrites_invalid_spears_config_file_with_defaults() {
        let timestamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
        let path = std::env::temp_dir().join(format!(
            "rummo-spears-{}-{}.toml",
            std::process::id(),
            timestamp.as_nanos()
        ));

        fs::write(&path, "[spear_mastery]\npvp_multiplier = -1.0\n").unwrap();
        let config = SpearsConfig::load(&path).unwrap();
        assert_eq!(config, SpearsConfig::default());
        assert_eq!(fs::read_to_string(&path).unwrap(), DEFAULT_CONFIG);

        fs::remove_file(path.with_added_extension("bak")).unwrap();
        fs::remove_file(&path).unwrap();
    }
}
