use std::path::Path;

use pumpkin_plugin_api::Result;
use serde::Deserialize;

use super::rupture_manager::{MIN_CHANCE, MIN_DAMAGE_PER_TICK};
use crate::config;

const DEFAULT_CONFIG: &str = include_str!("../../../config/swords.toml");

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(default)]
pub(crate) struct SwordsConfig {
    pub(crate) counter: CounterConfig,
    pub(crate) rupture: RuptureConfig,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(default)]
pub(crate) struct CounterConfig {
    pub(crate) max_chance: f64,
    pub(crate) max_level: u32,
    pub(crate) reflect_chance: f64,
}

impl Default for CounterConfig {
    fn default() -> Self {
        Self {
            max_chance: 0.30,
            max_level: 100,
            reflect_chance: 0.5,
        }
    }
}

#[derive(Clone, Copy, Deserialize)]
#[serde(default)]
pub(crate) struct RuptureConfig {
    pub(crate) max_chance: f64,
    pub(crate) max_damage_per_tick: f32,
    pub(crate) max_level: u32,
    pub(crate) duration_ticks: u32,
}

impl Default for RuptureConfig {
    fn default() -> Self {
        Self {
            max_chance: 0.66,
            max_damage_per_tick: 0.3,
            max_level: 90,
            duration_ticks: 20 * 3,
        }
    }
}

impl SwordsConfig {
    pub(crate) fn load(path: &Path) -> Result<Self> {
        config::load(path, DEFAULT_CONFIG, |config: Self| {
            config.validate()?;
            Ok(config)
        })
    }

    fn validate(&self) -> std::result::Result<(), String> {
        let Self { counter, rupture } = self;
        if !(0.0..=1.0).contains(&counter.max_chance) {
            return Err("counter.max_chance from 0.0 to 1.0".into());
        }
        if counter.max_level == 0 {
            return Err("counter.max_level of at least 1".into());
        }
        if !(0.0..=1.0).contains(&counter.reflect_chance) {
            return Err("counter.reflect_chance from 0.0 to 1.0".into());
        }
        if !(MIN_CHANCE..=1.0).contains(&rupture.max_chance) {
            return Err(format!("rupture.max_chance from {MIN_CHANCE} to 1.0"));
        }
        if !rupture.max_damage_per_tick.is_finite()
            || rupture.max_damage_per_tick < MIN_DAMAGE_PER_TICK
        {
            return Err(format!(
                "a finite rupture.max_damage_per_tick of at least {MIN_DAMAGE_PER_TICK}"
            ));
        }
        if rupture.max_level < 2 {
            return Err("rupture.max_level of at least 2".into());
        }
        if rupture.duration_ticks == 0 {
            return Err("rupture.duration_ticks of at least 1".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_the_default_swords_config() {
        let config: SwordsConfig = toml::from_str(DEFAULT_CONFIG).unwrap();
        assert!(config.validate().is_ok());
        assert_eq!(config.counter.max_chance, 0.30);
        assert_eq!(config.counter.max_level, 100);
        assert_eq!(config.counter.reflect_chance, 0.5);
        assert_eq!(config.rupture.max_chance, 0.66);
        assert_eq!(config.rupture.max_damage_per_tick, 0.3);
        assert_eq!(config.rupture.max_level, 90);
        assert_eq!(config.rupture.duration_ticks, 60);
    }

    #[test]
    fn rejects_out_of_range_values() {
        for contents in [
            "[counter]\nmax_chance = 1.1",
            "[counter]\nmax_chance = nan",
            "[counter]\nmax_level = 0",
            "[counter]\nreflect_chance = -0.1",
            "[rupture]\nmax_chance = 0.1",
            "[rupture]\nmax_damage_per_tick = inf",
            "[rupture]\nmax_level = 1",
            "[rupture]\nduration_ticks = 0",
        ] {
            let config: SwordsConfig = toml::from_str(contents).unwrap();
            assert!(config.validate().is_err(), "{contents}");
        }
    }

    #[test]
    fn overwrites_invalid_swords_config_file_with_defaults() {
        use std::fs;
        use std::time::{SystemTime, UNIX_EPOCH};

        let timestamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
        let path = std::env::temp_dir().join(format!(
            "rummo-swords-{}-{}.toml",
            std::process::id(),
            timestamp.as_nanos()
        ));

        fs::write(&path, "[rupture]\nmax_level = 1\n").unwrap();
        let config = SwordsConfig::load(&path).unwrap();
        assert_eq!(config.rupture.max_level, 90);
        assert_eq!(fs::read_to_string(&path).unwrap(), DEFAULT_CONFIG);

        fs::remove_file(path.with_added_extension("bak")).unwrap();
        fs::remove_file(&path).unwrap();
    }
}
