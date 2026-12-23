use std::path::Path;

use pumpkin_plugin_api::Result;
use serde::Deserialize;

use crate::config;

const DEFAULT_CONFIG: &str = include_str!("../../../config/herbalism.toml");

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct HerbalismConfig {
    pub(crate) double_drops: DoubleDropsConfig,
    pub(crate) green_thumb: GreenThumbConfig,
    pub(crate) shroom_thumb: ShroomThumbConfig,
    pub(crate) hylian_luck: HylianLuckConfig,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct DoubleDropsConfig {
    pub(crate) max_chance: f64,
    pub(crate) max_level: u32,
    pub(crate) green_terra_triple_chance: f64,
}

impl Default for DoubleDropsConfig {
    fn default() -> Self {
        Self {
            max_chance: 1.0,
            max_level: 100,
            green_terra_triple_chance: 1.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct GreenThumbConfig {
    pub(crate) crop_max_chance: f64,
    pub(crate) crop_max_level: u32,
    pub(crate) block_max_chance: f64,
    pub(crate) block_max_level: u32,
}

impl Default for GreenThumbConfig {
    fn default() -> Self {
        Self {
            crop_max_chance: 1.0,
            crop_max_level: 100,
            block_max_chance: 1.0,
            block_max_level: 100,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct ShroomThumbConfig {
    pub(crate) unlock_level: u32,
    pub(crate) max_chance: f64,
    pub(crate) max_level: u32,
}

impl Default for ShroomThumbConfig {
    fn default() -> Self {
        Self {
            unlock_level: 15,
            max_chance: 0.50,
            max_level: 100,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub(crate) struct HylianLuckGroupConfig {
    #[serde(default = "default_true")]
    pub(crate) enabled: bool,
    #[serde(default)]
    pub(crate) drops: Vec<String>,
}

const fn default_true() -> bool {
    true
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct HylianLuckConfig {
    pub(crate) unlock_level: u32,
    pub(crate) max_chance: f64,
    pub(crate) max_level: u32,
    pub(crate) bushes: HylianLuckGroupConfig,
    pub(crate) flowers: HylianLuckGroupConfig,
    pub(crate) pots: HylianLuckGroupConfig,
}

impl Default for HylianLuckConfig {
    fn default() -> Self {
        Self {
            unlock_level: 10,
            max_chance: 0.10,
            max_level: 100,
            bushes: HylianLuckGroupConfig {
                enabled: true,
                drops: vec![
                    "minecraft:melon_seeds".to_owned(),
                    "minecraft:pumpkin_seeds".to_owned(),
                    "minecraft:cocoa_beans".to_owned(),
                ],
            },
            flowers: HylianLuckGroupConfig {
                enabled: true,
                drops: vec![
                    "minecraft:potato".to_owned(),
                    "minecraft:carrot".to_owned(),
                    "minecraft:apple".to_owned(),
                ],
            },
            pots: HylianLuckGroupConfig {
                enabled: false,
                drops: vec![
                    "minecraft:diamond".to_owned(),
                    "minecraft:emerald".to_owned(),
                    "minecraft:gold_nugget".to_owned(),
                ],
            },
        }
    }
}

impl HerbalismConfig {
    pub(crate) fn load(path: &Path) -> Result<Self> {
        config::load(path, DEFAULT_CONFIG, |mut config: Self| {
            config.normalize();
            config.validate()?;
            Ok(config)
        })
    }

    fn normalize(&mut self) {
        for group in [
            &mut self.hylian_luck.bushes,
            &mut self.hylian_luck.flowers,
            &mut self.hylian_luck.pots,
        ] {
            for drop in &mut group.drops {
                let trimmed = drop.trim();
                if trimmed.len() != drop.len() {
                    *drop = trimmed.to_owned();
                }
            }
        }
    }

    fn validate(&self) -> std::result::Result<(), String> {
        let DoubleDropsConfig {
            max_chance,
            max_level,
            green_terra_triple_chance,
        } = self.double_drops;
        if !max_chance.is_finite() || !(0.0..=1.0).contains(&max_chance) {
            return Err("a finite double_drops.max_chance from 0.0 to 1.0".into());
        }
        if max_level == 0 {
            return Err("double_drops.max_level of at least 1".into());
        }
        if !green_terra_triple_chance.is_finite()
            || !(0.0..=1.0).contains(&green_terra_triple_chance)
        {
            return Err("a finite double_drops.green_terra_triple_chance from 0.0 to 1.0".into());
        }

        let GreenThumbConfig {
            crop_max_chance,
            crop_max_level,
            block_max_chance,
            block_max_level,
        } = self.green_thumb;
        if !crop_max_chance.is_finite() || !(0.0..=1.0).contains(&crop_max_chance) {
            return Err("a finite green_thumb.crop_max_chance from 0.0 to 1.0".into());
        }
        if crop_max_level == 0 {
            return Err("green_thumb.crop_max_level of at least 1".into());
        }
        if !block_max_chance.is_finite() || !(0.0..=1.0).contains(&block_max_chance) {
            return Err("a finite green_thumb.block_max_chance from 0.0 to 1.0".into());
        }
        if block_max_level == 0 {
            return Err("green_thumb.block_max_level of at least 1".into());
        }

        let ShroomThumbConfig {
            unlock_level,
            max_chance,
            max_level,
        } = self.shroom_thumb;
        if unlock_level == 0 {
            return Err("shroom_thumb.unlock_level of at least 1".into());
        }
        if !max_chance.is_finite() || !(0.0..=1.0).contains(&max_chance) {
            return Err("a finite shroom_thumb.max_chance from 0.0 to 1.0".into());
        }
        if max_level < unlock_level {
            return Err("shroom_thumb.max_level of at least shroom_thumb.unlock_level".into());
        }

        let HylianLuckConfig {
            unlock_level,
            max_chance,
            max_level,
            ref bushes,
            ref flowers,
            ref pots,
        } = self.hylian_luck;
        if unlock_level == 0 {
            return Err("hylian_luck.unlock_level of at least 1".into());
        }
        if !max_chance.is_finite() || !(0.0..=1.0).contains(&max_chance) {
            return Err("a finite hylian_luck.max_chance from 0.0 to 1.0".into());
        }
        if max_level < unlock_level {
            return Err("hylian_luck.max_level of at least hylian_luck.unlock_level".into());
        }

        for (name, group) in [("bushes", bushes), ("flowers", flowers), ("pots", pots)] {
            if group.enabled && group.drops.is_empty() {
                return Err(format!("non-empty hylian_luck.{name}.drops when enabled"));
            }
            if group.drops.iter().any(|item| item.is_empty()) {
                return Err(format!("non-empty item keys in hylian_luck.{name}.drops"));
            }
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
    fn loads_the_default_herbalism_config() {
        let mut config: HerbalismConfig = toml::from_str(DEFAULT_CONFIG).unwrap();
        config.normalize();
        assert!(config.validate().is_ok());
        assert_eq!(config, HerbalismConfig::default());
    }

    #[test]
    fn fills_missing_sections_and_fields_from_defaults() {
        let mut config: HerbalismConfig =
            toml::from_str("[shroom_thumb]\nunlock_level = 20\n").unwrap();
        config.normalize();
        assert!(config.validate().is_ok());
        assert_eq!(config.double_drops, DoubleDropsConfig::default());
        assert_eq!(config.green_thumb, GreenThumbConfig::default());
        assert_eq!(config.shroom_thumb.unlock_level, 20);
        assert_eq!(config.shroom_thumb.max_chance, 0.50);
        assert_eq!(config.hylian_luck, HylianLuckConfig::default());
    }

    #[test]
    fn rejects_invalid_herbalism_config_values() {
        for contents in [
            "[double_drops]\nmax_chance = -0.1",
            "[double_drops]\nmax_chance = 1.1",
            "[double_drops]\nmax_chance = nan",
            "[double_drops]\nmax_level = 0",
            "[double_drops]\ngreen_terra_triple_chance = 1.5",
            "[green_thumb]\ncrop_max_chance = -0.1",
            "[green_thumb]\ncrop_max_level = 0",
            "[green_thumb]\nblock_max_chance = 1.2",
            "[green_thumb]\nblock_max_level = 0",
            "[shroom_thumb]\nunlock_level = 0",
            "[shroom_thumb]\nmax_chance = 1.5",
            "[shroom_thumb]\nunlock_level = 50\nmax_level = 40",
            "[hylian_luck]\nunlock_level = 0",
            "[hylian_luck]\nmax_chance = -0.01",
            "[hylian_luck]\nunlock_level = 20\nmax_level = 10",
            "[hylian_luck.bushes]\nenabled = true\ndrops = []",
            "[hylian_luck.flowers]\nenabled = true\ndrops = [\"  \"]",
        ] {
            let mut config: HerbalismConfig = toml::from_str(contents).unwrap();
            config.normalize();
            assert!(config.validate().is_err(), "{contents}");
        }
    }

    #[test]
    fn allows_empty_drops_for_disabled_hylian_luck_group() {
        let mut config: HerbalismConfig =
            toml::from_str("[hylian_luck.pots]\nenabled = false\ndrops = []\n").unwrap();
        config.normalize();
        assert!(config.validate().is_ok());
    }

    #[test]
    fn overwrites_invalid_herbalism_config_file_with_defaults() {
        let timestamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
        let path = std::env::temp_dir().join(format!(
            "rummo-herbalism-{}-{}.toml",
            std::process::id(),
            timestamp.as_nanos()
        ));

        fs::write(&path, "[double_drops]\nmax_level = 0\n").unwrap();
        let config = HerbalismConfig::load(&path).unwrap();
        assert_eq!(config, HerbalismConfig::default());
        assert_eq!(fs::read_to_string(&path).unwrap(), DEFAULT_CONFIG);

        fs::remove_file(path.with_added_extension("bak")).unwrap();
        fs::remove_file(&path).unwrap();
    }
}
