use std::path::Path;

use pumpkin_plugin_api::Result;
use serde::Deserialize;

use crate::config;

const DEFAULT_CONFIG: &str = include_str!("../../../config/archery.toml");

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct ArcheryConfig {
    pub(crate) experience: ArcheryExperienceConfig,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct ArcheryExperienceConfig {
    pub(crate) multiplier: f32,
    pub(crate) max_damage: f32,
    pub(crate) min_force: f32,
}

impl Default for ArcheryExperienceConfig {
    fn default() -> Self {
        Self {
            multiplier: 1.0,
            max_damage: 100.0,
            min_force: 0.0,
        }
    }
}

impl ArcheryConfig {
    pub(crate) fn load(path: &Path) -> Result<Self> {
        config::load(path, DEFAULT_CONFIG, |config: Self| {
            config.validate()?;
            Ok(config)
        })
    }

    fn validate(&self) -> std::result::Result<(), String> {
        let ArcheryExperienceConfig {
            multiplier,
            max_damage,
            min_force,
        } = self.experience;
        if !multiplier.is_finite() || multiplier < 0.0 {
            return Err("a finite non-negative experience.multiplier".into());
        }
        if !max_damage.is_finite() || max_damage < 0.0 {
            return Err("a finite non-negative experience.max_damage".into());
        }
        if !min_force.is_finite() || !(0.0..=1.0).contains(&min_force) {
            return Err("a finite experience.min_force between 0.0 and 1.0".into());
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
    fn loads_the_default_archery_config() {
        let config: ArcheryConfig = toml::from_str(DEFAULT_CONFIG).unwrap();
        assert!(config.validate().is_ok());
        assert_eq!(config, ArcheryConfig::default());
    }

    #[test]
    fn fills_missing_sections_and_fields_from_defaults() {
        let config: ArcheryConfig = toml::from_str("").unwrap();
        assert!(config.validate().is_ok());
        assert_eq!(config, ArcheryConfig::default());

        let partial: ArcheryConfig =
            toml::from_str("[experience]\nmultiplier = 2.0\nmin_force = 0.25\n").unwrap();
        assert!(partial.validate().is_ok());
        assert_eq!(partial.experience.multiplier, 2.0);
        assert_eq!(partial.experience.max_damage, 100.0);
        assert_eq!(partial.experience.min_force, 0.25);
    }

    #[test]
    fn rejects_invalid_archery_experience_values() {
        for contents in [
            "[experience]\nmultiplier = -0.1",
            "[experience]\nmultiplier = nan",
            "[experience]\nmultiplier = inf",
            "[experience]\nmax_damage = -1.0",
            "[experience]\nmax_damage = nan",
            "[experience]\nmax_damage = inf",
            "[experience]\nmin_force = -0.1",
            "[experience]\nmin_force = 1.1",
            "[experience]\nmin_force = nan",
            "[experience]\nmin_force = inf",
        ] {
            let config: ArcheryConfig = toml::from_str(contents).unwrap();
            assert!(config.validate().is_err(), "{contents}");
        }
    }

    #[test]
    fn overwrites_invalid_archery_config_file_with_defaults() {
        let timestamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
        let path = std::env::temp_dir().join(format!(
            "rummo-archery-{}-{}.toml",
            std::process::id(),
            timestamp.as_nanos()
        ));

        fs::write(&path, "[experience]\nmin_force = 2.0\n").unwrap();
        let config = ArcheryConfig::load(&path).unwrap();
        assert_eq!(config, ArcheryConfig::default());
        assert_eq!(fs::read_to_string(&path).unwrap(), DEFAULT_CONFIG);

        fs::remove_file(path.with_added_extension("bak")).unwrap();
        fs::remove_file(&path).unwrap();
    }
}
