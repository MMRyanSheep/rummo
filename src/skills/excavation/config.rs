use std::collections::HashSet;
use std::path::Path;

use pumpkin_plugin_api::Result;
use serde::Deserialize;

use crate::config;
use crate::skills::placed_block_tracker;

const DEFAULT_CONFIG: &str = include_str!("../../../config/excavation_treasures.toml");
const MAX_STACK_AMOUNT: u8 = 64;

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct ExcavationConfig {
    pub(crate) giga_drill_breaker: GigaDrillBreakerConfig,
    pub(crate) treasures: Vec<TreasureEntry>,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct GigaDrillBreakerConfig {
    pub(crate) treasure_chance_multiplier: f64,
    pub(crate) xp_multiplier: f64,
}

impl Default for GigaDrillBreakerConfig {
    fn default() -> Self {
        Self {
            treasure_chance_multiplier: 3.0,
            xp_multiplier: 3.0,
        }
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub(crate) struct TreasureEntry {
    pub(crate) item: String,
    #[serde(default = "default_amount")]
    pub(crate) amount: u8,
    #[serde(default = "default_level")]
    pub(crate) level: u32,
    pub(crate) chance: f64,
    #[serde(default)]
    pub(crate) xp: u32,
    pub(crate) blocks: Vec<String>,
}

const fn default_amount() -> u8 {
    1
}

const fn default_level() -> u32 {
    1
}

impl ExcavationConfig {
    pub(crate) fn load(path: &Path) -> Result<Self> {
        config::load(path, DEFAULT_CONFIG, |mut config: Self| {
            config.normalize();
            config.validate()?;
            Ok(config)
        })
    }

    #[cfg(test)]
    pub(crate) fn bundled_default() -> Self {
        let mut config: Self = toml::from_str(DEFAULT_CONFIG).unwrap();
        config.normalize();
        config.validate().unwrap();
        config
    }

    /// Returns the lowest unlock level among configured treasures, if any exist.
    pub(crate) fn min_unlock_level(&self) -> Option<u32> {
        self.treasures.iter().map(|entry| entry.level).min()
    }

    /// Counts how many treasure entries are unlocked at `level`, the total count, and
    /// the next unlock level above `level` if any remain locked.
    pub(crate) fn unlocked_summary(&self, level: u32) -> (usize, usize, Option<u32>) {
        let mut unlocked = 0usize;
        let mut next_level: Option<u32> = None;
        for entry in &self.treasures {
            if entry.level <= level {
                unlocked += 1;
            } else {
                next_level = Some(next_level.map_or(entry.level, |curr| curr.min(entry.level)));
            }
        }
        (unlocked, self.treasures.len(), next_level)
    }

    /// Iterates over all unique normalized block IDs referenced by configured treasures.
    pub(crate) fn referenced_blocks(&self) -> impl Iterator<Item = &str> {
        let mut seen = HashSet::new();
        self.treasures
            .iter()
            .flat_map(|entry| entry.blocks.iter().map(String::as_str))
            .filter(move |&block| seen.insert(block))
    }

    fn normalize(&mut self) {
        for entry in &mut self.treasures {
            let trimmed_item = entry.item.trim();
            if trimmed_item.len() != entry.item.len() {
                entry.item = trimmed_item.to_owned();
            }
            let mut seen = HashSet::with_capacity(entry.blocks.len());
            let mut normalized_blocks = Vec::with_capacity(entry.blocks.len());
            for block in &entry.blocks {
                let id = placed_block_tracker::block_id(block.trim()).to_owned();
                if seen.insert(id.clone()) {
                    normalized_blocks.push(id);
                }
            }
            entry.blocks = normalized_blocks;
        }
    }

    fn validate(&self) -> std::result::Result<(), String> {
        let GigaDrillBreakerConfig {
            treasure_chance_multiplier,
            xp_multiplier,
        } = self.giga_drill_breaker;
        if !treasure_chance_multiplier.is_finite() || treasure_chance_multiplier < 1.0 {
            return Err("a finite giga_drill_breaker.treasure_chance_multiplier >= 1.0".into());
        }
        if !xp_multiplier.is_finite() || xp_multiplier < 1.0 {
            return Err("a finite giga_drill_breaker.xp_multiplier >= 1.0".into());
        }

        for (index, entry) in self.treasures.iter().enumerate() {
            if entry.item.is_empty() {
                return Err(format!("non-empty treasures[{index}].item"));
            }
            if entry.amount == 0 || entry.amount > MAX_STACK_AMOUNT {
                return Err(format!(
                    "treasures[{index}].amount between 1 and {MAX_STACK_AMOUNT}"
                ));
            }
            if entry.level == 0 {
                return Err(format!("treasures[{index}].level of at least 1"));
            }
            if !entry.chance.is_finite() || !(0.0..=1.0).contains(&entry.chance) {
                return Err(format!(
                    "a finite treasures[{index}].chance from 0.0 to 1.0"
                ));
            }
            if entry.blocks.is_empty() {
                return Err(format!("non-empty treasures[{index}].blocks"));
            }
            if entry.blocks.iter().any(String::is_empty) {
                return Err(format!("non-empty block IDs in treasures[{index}].blocks"));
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
    fn loads_the_default_excavation_treasures_config() {
        let config = ExcavationConfig::bundled_default();
        assert_eq!(config.giga_drill_breaker.treasure_chance_multiplier, 3.0);
        assert_eq!(config.giga_drill_breaker.xp_multiplier, 3.0);
        assert_eq!(config.treasures.len(), 20);
        assert_eq!(config.min_unlock_level(), Some(1));
        assert_eq!(config.unlocked_summary(1), (1, 20, Some(3)));
        assert_eq!(config.unlocked_summary(35), (12, 20, Some(50)));
        assert_eq!(config.unlocked_summary(100), (20, 20, None));
    }

    #[test]
    fn fills_missing_fields_from_defaults_and_normalizes_block_ids() {
        let mut config: ExcavationConfig = toml::from_str(
            r#"
[[treasures]]
item = " minecraft:diamond "
chance = 0.05
blocks = ["minecraft:dirt", " dirt ", "sand"]
"#,
        )
        .unwrap();
        config.normalize();
        config.validate().unwrap();

        assert_eq!(config.giga_drill_breaker, GigaDrillBreakerConfig::default());
        assert_eq!(config.treasures.len(), 1);
        assert_eq!(config.treasures[0].item, "minecraft:diamond");
        assert_eq!(config.treasures[0].amount, 1);
        assert_eq!(config.treasures[0].level, 1);
        assert_eq!(config.treasures[0].xp, 0);
        assert_eq!(config.treasures[0].blocks, vec!["dirt", "sand"]);
    }

    #[test]
    fn rejects_invalid_excavation_config_values() {
        for contents in [
            "[giga_drill_breaker]\ntreasure_chance_multiplier = 0.5",
            "[giga_drill_breaker]\ntreasure_chance_multiplier = nan",
            "[giga_drill_breaker]\nxp_multiplier = 0.0",
            "[giga_drill_breaker]\nxp_multiplier = inf",
            "[[treasures]]\nitem = \"  \"\nchance = 0.1\nblocks = [\"dirt\"]",
            "[[treasures]]\nitem = \"minecraft:diamond\"\namount = 0\nchance = 0.1\nblocks = [\"dirt\"]",
            "[[treasures]]\nitem = \"minecraft:diamond\"\namount = 65\nchance = 0.1\nblocks = [\"dirt\"]",
            "[[treasures]]\nitem = \"minecraft:diamond\"\nlevel = 0\nchance = 0.1\nblocks = [\"dirt\"]",
            "[[treasures]]\nitem = \"minecraft:diamond\"\nchance = -0.1\nblocks = [\"dirt\"]",
            "[[treasures]]\nitem = \"minecraft:diamond\"\nchance = 1.1\nblocks = [\"dirt\"]",
            "[[treasures]]\nitem = \"minecraft:diamond\"\nchance = nan\nblocks = [\"dirt\"]",
            "[[treasures]]\nitem = \"minecraft:diamond\"\nchance = 0.1\nblocks = []",
            "[[treasures]]\nitem = \"minecraft:diamond\"\nchance = 0.1\nblocks = [\"  \"]",
        ] {
            let mut config: ExcavationConfig = toml::from_str(contents).unwrap();
            config.normalize();
            assert!(config.validate().is_err(), "{contents}");
        }
    }

    #[test]
    fn overwrites_invalid_excavation_config_file_with_defaults() {
        let timestamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
        let path = std::env::temp_dir().join(format!(
            "rummo-excavation-{}-{}.toml",
            std::process::id(),
            timestamp.as_nanos()
        ));

        fs::write(&path, "[giga_drill_breaker]\nxp_multiplier = 0.0\n").unwrap();
        let config = ExcavationConfig::load(&path).unwrap();
        assert_eq!(config, ExcavationConfig::bundled_default());
        assert_eq!(fs::read_to_string(&path).unwrap(), DEFAULT_CONFIG);

        fs::remove_file(path.with_added_extension("bak")).unwrap();
        fs::remove_file(&path).unwrap();
    }
}
