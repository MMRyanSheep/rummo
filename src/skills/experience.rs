use std::path::Path;

use pumpkin_plugin_api::Result;
use serde::Deserialize;

use crate::config;
use crate::storage::Progress;

const DEFAULT_EXPERIENCE: &str = include_str!("../../config/experience.toml");

#[derive(Clone, Copy, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct ExperienceConfig {
    base_experience: u32,
    experience_per_level: u32,
    max_level: u32,
}

impl Default for ExperienceConfig {
    fn default() -> Self {
        Self {
            base_experience: 1020,
            experience_per_level: 20,
            max_level: 100,
        }
    }
}

impl ExperienceConfig {
    pub(super) fn load(path: &Path) -> Result<Self> {
        config::load(path, DEFAULT_EXPERIENCE, |config: Self| {
            config.validate()?;
            Ok(config)
        })
    }

    fn validate(&self) -> std::result::Result<(), &'static str> {
        if self.base_experience == 0 {
            return Err("a positive base_experience");
        }
        if self.max_level == 0 {
            return Err("max_level of at least 1");
        }
        let max_required = u64::from(self.base_experience)
            + u64::from(self.experience_per_level) * u64::from(self.max_level - 1);
        if max_required > u64::from(u32::MAX) {
            return Err("level-up experience requirements that fit in u32");
        }
        Ok(())
    }

    pub(super) fn max_level(&self) -> u32 {
        self.max_level
    }

    pub(super) fn required_experience(&self, level: u32) -> u32 {
        u64::from(self.base_experience)
            .saturating_add(u64::from(self.experience_per_level).saturating_mul(u64::from(level)))
            .min(u64::from(u32::MAX)) as u32
    }

    pub(super) fn progress_at_level(&self, level: u32, experience: u32) -> Progress {
        let level = level.clamp(1, self.max_level);
        let experience = if level >= self.max_level {
            experience
        } else {
            experience.min(self.required_experience(level) - 1)
        };
        Progress { level, experience }
    }

    pub(super) fn advance(&self, mut level: u32, mut experience: u64) -> Progress {
        if level < self.max_level && self.experience_per_level == 0 {
            let required = u64::from(self.base_experience);
            let affordable = (experience / required).min(u64::from(self.max_level - level)) as u32;
            level += affordable;
            experience -= u64::from(affordable) * required;
        } else {
            while level < self.max_level {
                let required = u64::from(self.required_experience(level));
                if experience < required {
                    break;
                }
                experience -= required;
                level += 1;
            }
        }
        Progress {
            level,
            experience: experience.min(u64::from(u32::MAX)) as u32,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_the_default_linear_experience_config() {
        let config: ExperienceConfig = toml::from_str(DEFAULT_EXPERIENCE).unwrap();
        assert!(config.validate().is_ok());
        assert_eq!(config.base_experience, 1020);
        assert_eq!(config.experience_per_level, 20);
        assert_eq!(config.max_level(), 100);
        assert_eq!(config.required_experience(1), 1040);
        assert_eq!(config.required_experience(50), 2020);
        assert_eq!(config.required_experience(99), 3000);
    }

    #[test]
    fn rejects_invalid_and_legacy_experience_configs() {
        for contents in [
            "base_experience = 0",
            "max_level = 0",
            "base_experience = 4294967295\nexperience_per_level = 1\nmax_level = 2",
        ] {
            let config: ExperienceConfig = toml::from_str(contents).unwrap();
            assert!(config.validate().is_err(), "{contents}");
        }

        let legacy = "base_experience = 100\nlevel_multiplier = 1.1\n";
        assert!(toml::from_str::<ExperienceConfig>(legacy).is_err());
    }

    #[test]
    fn overwrites_legacy_and_invalid_experience_config_files_with_defaults() {
        use std::fs;
        use std::time::{SystemTime, UNIX_EPOCH};

        let timestamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
        let path = std::env::temp_dir().join(format!(
            "rummo-experience-{}-{}.toml",
            std::process::id(),
            timestamp.as_nanos()
        ));

        for invalid in [
            "base_experience = 100\nlevel_multiplier = 1.1\n",
            "base_experience = 0\n",
        ] {
            fs::write(&path, invalid).unwrap();
            let config = ExperienceConfig::load(&path).unwrap();
            assert_eq!(config.base_experience, 1020);
            assert_eq!(config.experience_per_level, 20);
            assert_eq!(config.max_level(), 100);
            assert_eq!(fs::read_to_string(&path).unwrap(), DEFAULT_EXPERIENCE);
            let backup = path.with_added_extension("bak");
            assert_eq!(fs::read_to_string(&backup).unwrap(), invalid);
            fs::remove_file(backup).unwrap();
        }

        fs::remove_file(&path).unwrap();
    }

    #[test]
    fn advances_linearly_and_caps_at_max_level() {
        let config = ExperienceConfig::default();

        assert_eq!(
            config.advance(1, 1039),
            Progress {
                level: 1,
                experience: 1039
            }
        );
        assert_eq!(
            config.advance(1, 1040 + 1060 + 5),
            Progress {
                level: 3,
                experience: 5
            }
        );

        let total_to_max: u64 = (1..100)
            .map(|level| u64::from(config.required_experience(level)))
            .sum();
        assert_eq!(total_to_max, 199_980);
        assert_eq!(
            config.advance(1, total_to_max),
            Progress {
                level: 100,
                experience: 0
            }
        );
        assert_eq!(
            config.advance(1, total_to_max + 500),
            Progress {
                level: 100,
                experience: 500
            }
        );
        assert_eq!(
            config.advance(100, 10_000),
            Progress {
                level: 100,
                experience: 10_000
            }
        );
    }

    #[test]
    fn direct_level_changes_cap_experience_without_advancing() {
        let config = ExperienceConfig::default();

        assert_eq!(
            config.progress_at_level(1, 1200),
            Progress {
                level: 1,
                experience: 1039
            }
        );
        assert_eq!(
            config.progress_at_level(1, 1040),
            Progress {
                level: 1,
                experience: 1039
            }
        );
        assert_eq!(
            config.progress_at_level(3, 1079),
            Progress {
                level: 3,
                experience: 1079
            }
        );
        assert_eq!(
            config.progress_at_level(100, 5000),
            Progress {
                level: 100,
                experience: 5000
            }
        );
        assert_eq!(
            config.progress_at_level(u32::MAX, u32::MAX),
            Progress {
                level: 100,
                experience: u32::MAX
            }
        );
    }
}
