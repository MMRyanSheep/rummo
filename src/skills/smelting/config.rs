use std::path::Path;

use pumpkin_plugin_api::Result;
use serde::Deserialize;

use crate::config;

const DEFAULT_CONFIG: &str = include_str!("../../../config/smelting.toml");

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct FuelEfficiencyConfig {
    pub(crate) unlock_level: u32,
    pub(crate) max_level: u32,
    pub(crate) min_multiplier: f64,
    pub(crate) max_multiplier: f64,
}

impl Default for FuelEfficiencyConfig {
    fn default() -> Self {
        Self {
            unlock_level: 10,
            max_level: 100,
            min_multiplier: 1.0,
            max_multiplier: 4.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct SecondSmeltConfig {
    pub(crate) unlock_level: u32,
    pub(crate) max_level: u32,
    pub(crate) max_chance: f64,
}

impl Default for SecondSmeltConfig {
    fn default() -> Self {
        Self {
            unlock_level: 1,
            max_level: 100,
            max_chance: 1.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct SmeltingConfig {
    pub(crate) fuel_efficiency: FuelEfficiencyConfig,
    pub(crate) second_smelt: SecondSmeltConfig,
}

impl SmeltingConfig {
    pub(crate) fn load(path: &Path) -> Result<Self> {
        config::load(path, DEFAULT_CONFIG, |config: Self| {
            config.validate()?;
            Ok(config)
        })
    }

    fn validate(&self) -> std::result::Result<(), String> {
        let FuelEfficiencyConfig {
            unlock_level,
            max_level,
            min_multiplier,
            max_multiplier,
        } = self.fuel_efficiency;
        if unlock_level == 0 {
            return Err("fuel_efficiency.unlock_level of at least 1".into());
        }
        if max_level < unlock_level {
            return Err(
                "fuel_efficiency.max_level of at least fuel_efficiency.unlock_level".into(),
            );
        }
        if !min_multiplier.is_finite() || min_multiplier < 1.0 {
            return Err("a finite fuel_efficiency.min_multiplier of at least 1.0".into());
        }
        if !max_multiplier.is_finite() || max_multiplier < min_multiplier {
            return Err(
                "a finite fuel_efficiency.max_multiplier of at least fuel_efficiency.min_multiplier"
                    .into(),
            );
        }
        let SecondSmeltConfig {
            unlock_level,
            max_level,
            max_chance,
        } = self.second_smelt;
        if unlock_level == 0 {
            return Err("second_smelt.unlock_level of at least 1".into());
        }
        if max_level < unlock_level {
            return Err("second_smelt.max_level of at least second_smelt.unlock_level".into());
        }
        if !max_chance.is_finite() || !(0.0..=1.0).contains(&max_chance) {
            return Err("a finite second_smelt.max_chance from 0.0 to 1.0".into());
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
    fn loads_the_default_smelting_config() {
        let config: SmeltingConfig = toml::from_str(DEFAULT_CONFIG).unwrap();
        assert!(config.validate().is_ok());
        assert_eq!(config, SmeltingConfig::default());
    }

    #[test]
    fn fills_missing_sections_and_fields_from_defaults() {
        let config: SmeltingConfig =
            toml::from_str("[fuel_efficiency]\nmax_multiplier = 3.0\n").unwrap();
        assert!(config.validate().is_ok());
        assert_eq!(config.fuel_efficiency.unlock_level, 10);
        assert_eq!(config.fuel_efficiency.max_multiplier, 3.0);
        assert_eq!(config.second_smelt, SecondSmeltConfig::default());

        // Legacy configs that still specify removed `[understanding_the_art]` or `sources` load cleanly.
        let legacy: SmeltingConfig = toml::from_str(
            "[understanding_the_art]\nmax_multiplier = 4.0\n[second_smelt]\nmax_chance = 0.75\nsources = [\"raw_iron\", \"iron_ore\"]\n",
        )
        .unwrap();
        assert!(legacy.validate().is_ok());
        assert_eq!(legacy.second_smelt.unlock_level, 1);
        assert_eq!(legacy.second_smelt.max_level, 100);
        assert_eq!(legacy.second_smelt.max_chance, 0.75);
    }

    #[test]
    fn rejects_invalid_smelting_config_values() {
        for contents in [
            "[fuel_efficiency]\nunlock_level = 0",
            "[fuel_efficiency]\nunlock_level = 50\nmax_level = 40",
            "[fuel_efficiency]\nmin_multiplier = 0.5",
            "[fuel_efficiency]\nmin_multiplier = nan",
            "[fuel_efficiency]\nmin_multiplier = 2.0\nmax_multiplier = 1.5",
            "[fuel_efficiency]\nmax_multiplier = inf",
            "[second_smelt]\nunlock_level = 0",
            "[second_smelt]\nunlock_level = 20\nmax_level = 10",
            "[second_smelt]\nmax_chance = -0.1",
            "[second_smelt]\nmax_chance = 1.1",
            "[second_smelt]\nmax_chance = nan",
        ] {
            let config: SmeltingConfig = toml::from_str(contents).unwrap();
            assert!(config.validate().is_err(), "{contents}");
        }
    }

    #[test]
    fn overwrites_invalid_smelting_config_file_with_defaults() {
        let timestamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
        let path = std::env::temp_dir().join(format!(
            "rummo-smelting-{}-{}.toml",
            std::process::id(),
            timestamp.as_nanos()
        ));

        fs::write(&path, "[fuel_efficiency]\nmax_multiplier = 0.5\n").unwrap();
        let config = SmeltingConfig::load(&path).unwrap();
        assert_eq!(config.fuel_efficiency, FuelEfficiencyConfig::default());
        assert_eq!(fs::read_to_string(&path).unwrap(), DEFAULT_CONFIG);

        fs::remove_file(path.with_added_extension("bak")).unwrap();
        fs::remove_file(&path).unwrap();
    }
}
