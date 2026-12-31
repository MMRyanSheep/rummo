use std::path::Path;

use pumpkin_plugin_api::Result;
use serde::Deserialize;

use crate::config;

const DEFAULT_CONFIG: &str = include_str!("../../../config/tridents.toml");

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct TridentsConfig {
    pub(crate) experience: TridentsExperienceConfig,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct TridentsExperienceConfig {
    pub(crate) multiplier: f32,
    pub(crate) max_damage: f32,
}

impl Default for TridentsExperienceConfig {
    fn default() -> Self {
        Self {
            multiplier: 1.0,
            max_damage: 100.0,
        }
    }
}

impl TridentsConfig {
    pub(crate) fn load(path: &Path) -> Result<Self> {
        config::load(path, DEFAULT_CONFIG, |config: Self| {
            config.validate()?;
            Ok(config)
        })
    }

    fn validate(&self) -> std::result::Result<(), String> {
        let TridentsExperienceConfig {
            multiplier,
            max_damage,
        } = self.experience;
        if !multiplier.is_finite() || multiplier < 0.0 {
            return Err("a finite non-negative experience.multiplier".into());
        }
        if !max_damage.is_finite() || max_damage < 0.0 {
            return Err("a finite non-negative experience.max_damage".into());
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
    fn loads_the_default_tridents_config() {
        let config: TridentsConfig = toml::from_str(DEFAULT_CONFIG).unwrap();
        assert!(config.validate().is_ok());
        assert_eq!(config, TridentsConfig::default());
    }

    #[test]
    fn fills_missing_sections_and_fields_from_defaults() {
        let config: TridentsConfig = toml::from_str("").unwrap();
        assert!(config.validate().is_ok());
        assert_eq!(config, TridentsConfig::default());

        let partial: TridentsConfig = toml::from_str("[experience]\nmultiplier = 1.5\n").unwrap();
        assert!(partial.validate().is_ok());
        assert_eq!(partial.experience.multiplier, 1.5);
        assert_eq!(partial.experience.max_damage, 100.0);
    }

    #[test]
    fn rejects_invalid_tridents_experience_values() {
        for contents in [
            "[experience]\nmultiplier = -0.1",
            "[experience]\nmultiplier = nan",
            "[experience]\nmultiplier = inf",
            "[experience]\nmax_damage = -1.0",
            "[experience]\nmax_damage = nan",
            "[experience]\nmax_damage = inf",
        ] {
            let config: TridentsConfig = toml::from_str(contents).unwrap();
            assert!(config.validate().is_err(), "{contents}");
        }
    }

    #[test]
    fn overwrites_invalid_tridents_config_file_with_defaults() {
        let timestamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
        let path = std::env::temp_dir().join(format!(
            "rummo-tridents-{}-{}.toml",
            std::process::id(),
            timestamp.as_nanos()
        ));

        fs::write(&path, "[experience]\nmultiplier = -1.0\n").unwrap();
        let config = TridentsConfig::load(&path).unwrap();
        assert_eq!(config, TridentsConfig::default());
        assert_eq!(fs::read_to_string(&path).unwrap(), DEFAULT_CONFIG);

        fs::remove_file(path.with_added_extension("bak")).unwrap();
        fs::remove_file(&path).unwrap();
    }
}
