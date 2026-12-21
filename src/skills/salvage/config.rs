use std::collections::HashMap;
use std::path::Path;

use pumpkin_plugin_api::Result;
use serde::Deserialize;

use crate::config;
use crate::fast_hash::FxHashMap;
use crate::vanilla_key;

const DEFAULT_CONFIG: &str = include_str!("../../../config/salvage.toml");
const MAX_STACK_QUANTITY: u8 = 64;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct ScrapCollectorConfig {
    pub(crate) max_level: u32,
    pub(crate) min_yield: f64,
    pub(crate) max_yield: f64,
}

impl Default for ScrapCollectorConfig {
    fn default() -> Self {
        Self {
            max_level: 100,
            min_yield: 0.25,
            max_yield: 1.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(default)]
pub(crate) struct AdvancedSalvageConfig {
    pub(crate) unlock_level: u32,
}

impl Default for AdvancedSalvageConfig {
    fn default() -> Self {
        Self { unlock_level: 35 }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct ArcaneSalvageConfig {
    pub(crate) unlock_level: u32,
    pub(crate) max_level: u32,
    pub(crate) base_full_chance: f64,
    pub(crate) max_full_chance: f64,
    pub(crate) base_partial_chance: f64,
    pub(crate) max_partial_chance: f64,
    pub(crate) extract_curses: bool,
}

impl Default for ArcaneSalvageConfig {
    fn default() -> Self {
        Self {
            unlock_level: 15,
            max_level: 100,
            base_full_chance: 0.05,
            max_full_chance: 0.35,
            base_partial_chance: 0.05,
            max_partial_chance: 0.20,
            extract_curses: false,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub(crate) struct SalvageItemEntry {
    pub(crate) material: String,
    pub(crate) max_quantity: u8,
    #[serde(default = "default_min_level")]
    pub(crate) min_level: u32,
}

const fn default_min_level() -> u32 {
    1
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct RawSalvageConfig {
    scrap_collector: ScrapCollectorConfig,
    advanced_salvage: AdvancedSalvageConfig,
    arcane_salvage: ArcaneSalvageConfig,
    items: Option<HashMap<String, SalvageItemEntry>>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SalvageConfig {
    pub(crate) scrap_collector: ScrapCollectorConfig,
    pub(crate) advanced_salvage: AdvancedSalvageConfig,
    pub(crate) arcane_salvage: ArcaneSalvageConfig,
    items: FxHashMap<String, SalvageItemEntry>,
}

impl SalvageConfig {
    pub(crate) fn load(path: &Path) -> Result<Self> {
        config::load(path, DEFAULT_CONFIG, Self::from_raw)
    }

    /// Looks up a salvage entry for a vanilla (`minecraft:` or bare) or custom registry key.
    pub(crate) fn item(&self, registry_key: &str) -> Option<&SalvageItemEntry> {
        let normalized = normalize_item_key(registry_key);
        self.items.get(normalized)
    }

    fn from_raw(raw: RawSalvageConfig) -> Result<Self> {
        let raw_items = match raw.items {
            Some(items) => items,
            None => default_items()?,
        };
        let mut items = FxHashMap::with_capacity_and_hasher(raw_items.len(), Default::default());
        for (key, entry) in raw_items {
            let trimmed = key.trim();
            if trimmed.is_empty() {
                return Err("items entry key must not be empty".into());
            }
            let normalized = normalize_item_key(trimmed).to_owned();
            if items.insert(normalized.clone(), entry).is_some() {
                return Err(format!("duplicate salvage item entry `{normalized}`"));
            }
        }
        let config = Self {
            scrap_collector: raw.scrap_collector,
            advanced_salvage: raw.advanced_salvage,
            arcane_salvage: raw.arcane_salvage,
            items,
        };
        config.validate()?;
        Ok(config)
    }

    fn validate(&self) -> std::result::Result<(), String> {
        let ScrapCollectorConfig {
            max_level,
            min_yield,
            max_yield,
        } = self.scrap_collector;
        if max_level == 0 {
            return Err("scrap_collector.max_level of at least 1".into());
        }
        if !min_yield.is_finite() || !(0.0..=1.0).contains(&min_yield) {
            return Err("a finite scrap_collector.min_yield from 0.0 to 1.0".into());
        }
        if !max_yield.is_finite() || !(min_yield..=1.0).contains(&max_yield) {
            return Err("a finite scrap_collector.max_yield from min_yield to 1.0".into());
        }

        if self.advanced_salvage.unlock_level == 0 {
            return Err("advanced_salvage.unlock_level of at least 1".into());
        }

        let ArcaneSalvageConfig {
            unlock_level,
            max_level,
            base_full_chance,
            max_full_chance,
            base_partial_chance,
            max_partial_chance,
            extract_curses: _,
        } = self.arcane_salvage;
        if unlock_level == 0 {
            return Err("arcane_salvage.unlock_level of at least 1".into());
        }
        if max_level < unlock_level {
            return Err("arcane_salvage.max_level of at least arcane_salvage.unlock_level".into());
        }
        if !base_full_chance.is_finite() || !(0.0..=1.0).contains(&base_full_chance) {
            return Err("a finite arcane_salvage.base_full_chance from 0.0 to 1.0".into());
        }
        if !max_full_chance.is_finite() || !(base_full_chance..=1.0).contains(&max_full_chance) {
            return Err(
                "a finite arcane_salvage.max_full_chance from base_full_chance to 1.0".into(),
            );
        }
        if !base_partial_chance.is_finite() || !(0.0..=1.0).contains(&base_partial_chance) {
            return Err("a finite arcane_salvage.base_partial_chance from 0.0 to 1.0".into());
        }
        if !max_partial_chance.is_finite()
            || !(base_partial_chance..=1.0).contains(&max_partial_chance)
        {
            return Err(
                "a finite arcane_salvage.max_partial_chance from base_partial_chance to 1.0".into(),
            );
        }
        if base_full_chance + base_partial_chance > 1.0 {
            return Err(
                "arcane_salvage.base_full_chance + base_partial_chance must be at most 1.0".into(),
            );
        }
        if max_full_chance + max_partial_chance > 1.0 {
            return Err(
                "arcane_salvage.max_full_chance + max_partial_chance must be at most 1.0".into(),
            );
        }

        for (key, entry) in &self.items {
            if entry.material.trim().is_empty() {
                return Err(format!("items.{key}.material must not be empty"));
            }
            if entry.max_quantity == 0 || entry.max_quantity > MAX_STACK_QUANTITY {
                return Err(format!(
                    "items.{key}.max_quantity must be between 1 and {MAX_STACK_QUANTITY}"
                ));
            }
            if entry.min_level == 0 {
                return Err(format!("items.{key}.min_level of at least 1"));
            }
        }
        Ok(())
    }
}

fn default_items() -> Result<HashMap<String, SalvageItemEntry>> {
    let raw: RawSalvageConfig = toml::from_str(DEFAULT_CONFIG)
        .map_err(|error| format!("Cannot parse bundled salvage defaults: {error}"))?;
    Ok(raw.items.unwrap_or_default())
}

fn normalize_item_key(key: &str) -> &str {
    vanilla_key(key).unwrap_or(key)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;

    #[test]
    fn loads_the_default_salvage_config() {
        let raw: RawSalvageConfig = toml::from_str(DEFAULT_CONFIG).unwrap();
        let config = SalvageConfig::from_raw(raw).unwrap();
        assert_eq!(config.scrap_collector, ScrapCollectorConfig::default());
        assert_eq!(config.advanced_salvage, AdvancedSalvageConfig::default());
        assert_eq!(config.arcane_salvage, ArcaneSalvageConfig::default());

        let iron_pickaxe = config.item("minecraft:iron_pickaxe").unwrap();
        assert_eq!(iron_pickaxe.material, "minecraft:iron_ingot");
        assert_eq!(iron_pickaxe.max_quantity, 3);
        assert_eq!(iron_pickaxe.min_level, 1);

        let copper_spear = config.item("copper_spear").unwrap();
        assert_eq!(copper_spear.material, "minecraft:copper_ingot");
        assert_eq!(copper_spear.max_quantity, 1);

        let diamond_chest = config.item("minecraft:diamond_chestplate").unwrap();
        assert_eq!(diamond_chest.material, "minecraft:diamond");
        assert_eq!(diamond_chest.max_quantity, 8);
        assert_eq!(diamond_chest.min_level, 5);

        let netherite_chest = config.item("minecraft:netherite_chestplate").unwrap();
        assert_eq!(netherite_chest.material, "minecraft:netherite_ingot");
        assert_eq!(netherite_chest.max_quantity, 1);
        assert_eq!(netherite_chest.min_level, 10);

        assert!(config.item("minecraft:turtle_helmet").is_some());
        assert!(config.item("minecraft:shears").is_some());
        assert!(config.item("minecraft:shield").is_some());
        assert!(config.item("minecraft:dirt").is_none());
    }

    #[test]
    fn fills_missing_sections_and_fields_from_defaults() {
        let raw: RawSalvageConfig =
            toml::from_str("[advanced_salvage]\nunlock_level = 20\n").unwrap();
        let config = SalvageConfig::from_raw(raw).unwrap();
        assert_eq!(config.scrap_collector, ScrapCollectorConfig::default());
        assert_eq!(config.advanced_salvage.unlock_level, 20);
        assert_eq!(config.arcane_salvage, ArcaneSalvageConfig::default());
        assert!(config.item("minecraft:iron_sword").is_some());
    }

    #[test]
    fn rejects_invalid_salvage_config_values() {
        for contents in [
            "[scrap_collector]\nmax_level = 0",
            "[scrap_collector]\nmin_yield = -0.1",
            "[scrap_collector]\nmin_yield = 0.8\nmax_yield = 0.5",
            "[scrap_collector]\nmax_yield = 1.2",
            "[advanced_salvage]\nunlock_level = 0",
            "[arcane_salvage]\nunlock_level = 0",
            "[arcane_salvage]\nunlock_level = 50\nmax_level = 40",
            "[arcane_salvage]\nbase_full_chance = 0.6\nbase_partial_chance = 0.5",
            "[arcane_salvage]\nmax_full_chance = 0.8\nmax_partial_chance = 0.3",
            "[items.iron_sword]\nmaterial = \"\"\nmax_quantity = 2\nmin_level = 1",
            "[items.iron_sword]\nmaterial = \"minecraft:iron_ingot\"\nmax_quantity = 0\nmin_level = 1",
            "[items.iron_sword]\nmaterial = \"minecraft:iron_ingot\"\nmax_quantity = 65\nmin_level = 1",
            "[items.iron_sword]\nmaterial = \"minecraft:iron_ingot\"\nmax_quantity = 2\nmin_level = 0",
        ] {
            let raw: RawSalvageConfig = toml::from_str(contents).unwrap();
            assert!(SalvageConfig::from_raw(raw).is_err(), "{contents}");
        }
    }

    #[test]
    fn overwrites_invalid_salvage_config_file_with_defaults() {
        let timestamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
        let path = std::env::temp_dir().join(format!(
            "rummo-salvage-{}-{}.toml",
            std::process::id(),
            timestamp.as_nanos()
        ));

        fs::write(&path, "[advanced_salvage]\nunlock_level = 0\n").unwrap();
        let config = SalvageConfig::load(&path).unwrap();
        assert_eq!(config.advanced_salvage, AdvancedSalvageConfig::default());
        assert_eq!(fs::read_to_string(&path).unwrap(), DEFAULT_CONFIG);

        fs::remove_file(path.with_added_extension("bak")).unwrap();
        fs::remove_file(&path).unwrap();
    }
}
