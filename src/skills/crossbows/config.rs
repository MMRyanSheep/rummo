use std::path::Path;

use pumpkin_plugin_api::Result;
use serde::Deserialize;

use crate::config;

const DEFAULT_CONFIG: &str = include_str!("../../../config/crossbows.toml");

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct CrossbowsConfig {
    pub(crate) experience: CrossbowsExperienceConfig,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct CrossbowsExperienceConfig {
    pub(crate) multiplier: f32,
    pub(crate) max_damage: f32,
    pub(crate) max_distance: f32,
    pub(crate) max_distance_multiplier: f32,
}

impl Default for CrossbowsExperienceConfig {
    fn default() -> Self {
        Self {
            multiplier: 1.0,
            max_damage: 100.0,
            max_distance: 50.0,
            max_distance_multiplier: 2.25,
        }
    }
}

impl CrossbowsConfig {
    pub(crate) fn load(path: &Path) -> Result<Self> {
        config::load(path, DEFAULT_CONFIG, |config: Self| {
            config.validate()?;
            Ok(config)
        })
    }

    fn validate(&self) -> std::result::Result<(), String> {
        let CrossbowsExperienceConfig {
            multiplier,
            max_damage,
            max_distance,
            max_distance_multiplier,
        } = self.experience;
        if !multiplier.is_finite() || multiplier < 0.0 {
            return Err("a finite non-negative experience.multiplier".into());
        }
        if !max_damage.is_finite() || max_damage < 0.0 {
            return Err("a finite non-negative experience.max_damage".into());
        }
        if !max_distance.is_finite() || max_distance < 0.0 {
            return Err("a finite non-negative experience.max_distance".into());
        }
        if !max_distance_multiplier.is_finite() || max_distance_multiplier < 1.0 {
            return Err("a finite experience.max_distance_multiplier >= 1.0".into());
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
    fn loads_the_default_crossbows_config() {
        let config: CrossbowsConfig = toml::from_str(DEFAULT_CONFIG).unwrap();
        assert!(config.validate().is_ok());
        assert_eq!(config, CrossbowsConfig::default());
    }

    #[test]
    fn fills_missing_sections_and_fields_from_defaults() {
        let config: CrossbowsConfig = toml::from_str("").unwrap();
        assert!(config.validate().is_ok());
        assert_eq!(config, CrossbowsConfig::default());

        let partial: CrossbowsConfig =
            toml::from_str("[experience]\nmultiplier = 1.5\nmax_distance = 40.0\n").unwrap();
        assert!(partial.validate().is_ok());
        assert_eq!(partial.experience.multiplier, 1.5);
        assert_eq!(partial.experience.max_damage, 100.0);
        assert_eq!(partial.experience.max_distance, 40.0);
        assert_eq!(partial.experience.max_distance_multiplier, 2.25);
    }

    #[test]
    fn rejects_invalid_crossbows_experience_values() {
        for contents in [
            "[experience]\nmultiplier = -0.1",
            "[experience]\nmultiplier = nan",
            "[experience]\nmultiplier = inf",
            "[experience]\nmax_damage = -1.0",
            "[experience]\nmax_damage = nan",
            "[experience]\nmax_damage = inf",
            "[experience]\nmax_distance = -1.0",
            "[experience]\nmax_distance = nan",
            "[experience]\nmax_distance = inf",
            "[experience]\nmax_distance_multiplier = 0.9",
            "[experience]\nmax_distance_multiplier = nan",
            "[experience]\nmax_distance_multiplier = inf",
        ] {
            let config: CrossbowsConfig = toml::from_str(contents).unwrap();
            assert!(config.validate().is_err(), "{contents}");
        }
    }

    #[test]
    fn overwrites_invalid_crossbows_config_file_with_defaults() {
        let timestamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
        let path = std::env::temp_dir().join(format!(
            "rummo-crossbows-{}-{}.toml",
            std::process::id(),
            timestamp.as_nanos()
        ));

        fs::write(&path, "[experience]\nmax_distance_multiplier = 0.5\n").unwrap();
        let config = CrossbowsConfig::load(&path).unwrap();
        assert_eq!(config, CrossbowsConfig::default());
        assert_eq!(fs::read_to_string(&path).unwrap(), DEFAULT_CONFIG);

        fs::remove_file(path.with_added_extension("bak")).unwrap();
        fs::remove_file(&path).unwrap();
    }
}
