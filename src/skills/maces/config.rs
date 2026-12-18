use std::path::Path;

use pumpkin_plugin_api::Result;
use serde::Deserialize;

use crate::config;

const DEFAULT_CONFIG: &str = include_str!("../../../config/maces.toml");

const DEFAULT_CRIPPLE_PVP_DURATION_TICKS: u32 = 20;
const DEFAULT_CRIPPLE_PVE_DURATION_TICKS: u32 = 30;
const DEFAULT_CRIPPLE_PVP_AMPLIFIER: u8 = 1;
const DEFAULT_CRIPPLE_PVE_AMPLIFIER: u8 = 2;

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct MacesConfig {
    pub(crate) cripple: CrippleConfig,
    pub(crate) crush: CrushConfig,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct CrippleConfig {
    pub(crate) unlock_level: u32,
    pub(crate) base_chance: f64,
    pub(crate) chance_multiplier: f64,
    pub(crate) max_chance: f64,
    pub(crate) pvp_duration_ticks: u32,
    pub(crate) pvp_amplifier: u8,
    pub(crate) pve_duration_ticks: u32,
    pub(crate) pve_amplifier: u8,
}

impl Default for CrippleConfig {
    fn default() -> Self {
        Self {
            unlock_level: 5,
            base_chance: 0.10,
            chance_multiplier: 0.0031,
            max_chance: 0.33,
            pvp_duration_ticks: DEFAULT_CRIPPLE_PVP_DURATION_TICKS,
            pvp_amplifier: DEFAULT_CRIPPLE_PVP_AMPLIFIER,
            pve_duration_ticks: DEFAULT_CRIPPLE_PVE_DURATION_TICKS,
            pve_amplifier: DEFAULT_CRIPPLE_PVE_AMPLIFIER,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct CrushConfig {
    pub(crate) unlock_level: u32,
    pub(crate) base_damage: f32,
    pub(crate) damage_multiplier: f32,
    pub(crate) max_damage: f32,
    pub(crate) pvp_multiplier: f32,
}

impl Default for CrushConfig {
    fn default() -> Self {
        Self {
            unlock_level: 10,
            base_damage: 1.5,
            damage_multiplier: 0.0375,
            max_damage: 4.5,
            pvp_multiplier: 0.5,
        }
    }
}

impl MacesConfig {
    pub(crate) fn load(path: &Path) -> Result<Self> {
        config::load(path, DEFAULT_CONFIG, |config: Self| {
            config.validate()?;
            Ok(config)
        })
    }

    fn validate(&self) -> std::result::Result<(), String> {
        let Self { cripple, crush } = self;
        if cripple.unlock_level == 0 {
            return Err("cripple.unlock_level of at least 1".into());
        }
        if !(0.0..=1.0).contains(&cripple.base_chance) {
            return Err("cripple.base_chance from 0.0 to 1.0".into());
        }
        if !cripple.chance_multiplier.is_finite() || cripple.chance_multiplier < 0.0 {
            return Err("a finite non-negative cripple.chance_multiplier".into());
        }
        if !(cripple.base_chance..=1.0).contains(&cripple.max_chance) {
            return Err("cripple.max_chance from cripple.base_chance to 1.0".into());
        }
        if cripple.pvp_duration_ticks == 0 {
            return Err("cripple.pvp_duration_ticks of at least 1".into());
        }
        if cripple.pve_duration_ticks == 0 {
            return Err("cripple.pve_duration_ticks of at least 1".into());
        }

        if crush.unlock_level == 0 {
            return Err("crush.unlock_level of at least 1".into());
        }
        if !crush.base_damage.is_finite() || crush.base_damage < 0.0 {
            return Err("a finite non-negative crush.base_damage".into());
        }
        if !crush.damage_multiplier.is_finite() || crush.damage_multiplier < 0.0 {
            return Err("a finite non-negative crush.damage_multiplier".into());
        }
        if !crush.max_damage.is_finite() || crush.max_damage < crush.base_damage {
            return Err("a finite crush.max_damage of at least crush.base_damage".into());
        }
        if !crush.pvp_multiplier.is_finite() || crush.pvp_multiplier < 0.0 {
            return Err("a finite non-negative crush.pvp_multiplier".into());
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
    fn loads_the_default_maces_config() {
        let config: MacesConfig = toml::from_str(DEFAULT_CONFIG).unwrap();
        assert!(config.validate().is_ok());
        assert_eq!(config, MacesConfig::default());
    }

    #[test]
    fn fills_missing_fields_from_defaults() {
        let config: MacesConfig = toml::from_str("[crush]\npvp_multiplier = 0.75\n").unwrap();
        assert!(config.validate().is_ok());
        assert_eq!(config.cripple, CrippleConfig::default());
        assert_eq!(config.crush.pvp_multiplier, 0.75);
        assert_eq!(config.crush.unlock_level, 10);
        assert_eq!(config.crush.base_damage, 1.5);
        assert_eq!(config.crush.damage_multiplier, 0.0375);
        assert_eq!(config.crush.max_damage, 4.5);
    }

    #[test]
    fn rejects_invalid_maces_config_values() {
        for contents in [
            "[cripple]\nunlock_level = 0",
            "[cripple]\nbase_chance = -0.1",
            "[cripple]\nbase_chance = 1.1",
            "[cripple]\nbase_chance = nan",
            "[cripple]\nchance_multiplier = -0.001",
            "[cripple]\nchance_multiplier = inf",
            "[cripple]\nmax_chance = 0.05",
            "[cripple]\nmax_chance = 1.1",
            "[cripple]\npvp_duration_ticks = 0",
            "[cripple]\npve_duration_ticks = 0",
            "[crush]\nunlock_level = 0",
            "[crush]\nbase_damage = -1.0",
            "[crush]\nbase_damage = nan",
            "[crush]\ndamage_multiplier = -0.01",
            "[crush]\ndamage_multiplier = inf",
            "[crush]\nmax_damage = 1.0",
            "[crush]\npvp_multiplier = -0.1",
            "[crush]\npvp_multiplier = nan",
        ] {
            let config: MacesConfig = toml::from_str(contents).unwrap();
            assert!(config.validate().is_err(), "{contents}");
        }
    }

    #[test]
    fn overwrites_invalid_maces_config_file_with_defaults() {
        let timestamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
        let path = std::env::temp_dir().join(format!(
            "rummo-maces-{}-{}.toml",
            std::process::id(),
            timestamp.as_nanos()
        ));

        fs::write(&path, "[crush]\npvp_multiplier = -1.0\n").unwrap();
        let config = MacesConfig::load(&path).unwrap();
        assert_eq!(config, MacesConfig::default());
        assert_eq!(fs::read_to_string(&path).unwrap(), DEFAULT_CONFIG);

        fs::remove_file(path.with_added_extension("bak")).unwrap();
        fs::remove_file(&path).unwrap();
    }
}
