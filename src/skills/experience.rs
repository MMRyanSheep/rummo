use std::path::Path;

use pumpkin_plugin_api::Result;
use serde::Deserialize;

use crate::config;
use crate::storage::Progress;

const DEFAULT_EXPERIENCE: &str = include_str!("../../config/experience.toml");
const MAX_CACHED_LEVELS: usize = 4096;

#[derive(Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct ExperienceConfig {
    max_level: u32,
    #[serde(rename = "Exponential_Values")]
    exponential_values: ExponentialValues,
    #[serde(skip)]
    required_table: Vec<u32>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct ExponentialValues {
    multiplier: f64,
    exponent: f64,
    base: f64,
}

impl Default for ExponentialValues {
    fn default() -> Self {
        Self {
            multiplier: 0.1,
            exponent: 1.80,
            base: 2000.0,
        }
    }
}

impl Default for ExperienceConfig {
    fn default() -> Self {
        let mut config = Self {
            max_level: 100,
            exponential_values: ExponentialValues::default(),
            required_table: Vec::new(),
        };
        config.populate_table();
        config
    }
}

impl ExperienceConfig {
    pub(super) fn load(path: &Path) -> Result<Self> {
        config::load(path, DEFAULT_EXPERIENCE, |mut config: Self| {
            config.validate()?;
            config.populate_table();
            Ok(config)
        })
    }

    fn populate_table(&mut self) {
        let count = (self.max_level as usize).min(MAX_CACHED_LEVELS);
        let mut table = Vec::with_capacity(count);
        for level in 1..=count {
            table.push(self.compute_required_experience(level as u32));
        }
        self.required_table = table;
    }

    fn raw_required_experience(&self, level: u32) -> f64 {
        let ExponentialValues {
            multiplier,
            exponent,
            base,
        } = self.exponential_values;
        (multiplier * f64::from(level).powf(exponent) + base).round()
    }

    fn compute_required_experience(&self, level: u32) -> u32 {
        self.raw_required_experience(level)
            .clamp(1.0, f64::from(u32::MAX)) as u32
    }

    fn validate(&self) -> std::result::Result<(), &'static str> {
        let ExponentialValues {
            multiplier,
            exponent,
            base,
        } = self.exponential_values;
        if self.max_level == 0 {
            return Err("max_level of at least 1");
        }
        if !multiplier.is_finite() || multiplier <= 0.0 {
            return Err("a finite, positive Exponential_Values.multiplier");
        }
        if !exponent.is_finite() || exponent <= 0.0 {
            return Err("a finite, positive Exponential_Values.exponent");
        }
        if !base.is_finite() || base <= 0.0 {
            return Err("a finite, positive Exponential_Values.base");
        }
        let min_required = self.raw_required_experience(1);
        if !min_required.is_finite() || min_required < 1.0 {
            return Err("level-up experience requirements of at least 1");
        }
        let max_required = self.raw_required_experience(self.max_level);
        if !max_required.is_finite() || max_required > f64::from(u32::MAX) {
            return Err("level-up experience requirements that fit in u32");
        }
        Ok(())
    }

    pub(super) fn max_level(&self) -> u32 {
        self.max_level
    }

    #[inline]
    pub(super) fn required_experience(&self, level: u32) -> u32 {
        if let Some(index) = level.checked_sub(1).map(|i| i as usize)
            && let Some(&cached) = self.required_table.get(index)
        {
            return cached;
        }
        self.compute_required_experience(level)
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
        while level < self.max_level {
            let required = u64::from(self.required_experience(level));
            if experience < required {
                break;
            }
            experience -= required;
            level += 1;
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
    fn loads_the_default_exponential_experience_config() {
        let config: ExperienceConfig = toml::from_str(DEFAULT_EXPERIENCE).unwrap();
        assert!(config.validate().is_ok());
        assert_eq!(config.exponential_values.multiplier, 0.1);
        assert_eq!(config.exponential_values.exponent, 1.80);
        assert_eq!(config.exponential_values.base, 2000.0);
        assert_eq!(config.max_level(), 100);
        assert_eq!(config.required_experience(1), 2000);
        assert_eq!(config.required_experience(2), 2000);
        assert_eq!(config.required_experience(3), 2001);
        assert_eq!(config.required_experience(50), 2114);
        assert_eq!(config.required_experience(99), 2391);
        assert_eq!(config.required_experience(100), 2398);
    }

    #[test]
    fn rejects_invalid_and_legacy_experience_configs() {
        for contents in [
            "max_level = 0",
            "[Exponential_Values]\nmultiplier = 0.0",
            "[Exponential_Values]\nmultiplier = -0.1",
            "[Exponential_Values]\nmultiplier = nan",
            "[Exponential_Values]\nmultiplier = inf",
            "[Exponential_Values]\nmultiplier = -inf",
            "[Exponential_Values]\nexponent = 0.0",
            "[Exponential_Values]\nexponent = -1.8",
            "[Exponential_Values]\nexponent = nan",
            "[Exponential_Values]\nexponent = inf",
            "[Exponential_Values]\nbase = 0",
            "[Exponential_Values]\nbase = -10",
            "[Exponential_Values]\nbase = nan",
            "[Exponential_Values]\nbase = inf",
            "[Exponential_Values]\nmultiplier = 0.1\nbase = 0.2",
            "max_level = 1\n[Exponential_Values]\nmultiplier = 0.6\nexponent = 1.0\nbase = 4294967295",
            "max_level = 100\n[Exponential_Values]\nmultiplier = 1.0\nexponent = 1000.0\nbase = 1.0",
            "max_level = 2\n[Exponential_Values]\nmultiplier = 2147483648.0\nexponent = 1.0\nbase = 1.0",
        ] {
            let config: ExperienceConfig = toml::from_str(contents).unwrap();
            assert!(config.validate().is_err(), "{contents}");
        }

        for legacy in [
            "base_experience = 1020\nexperience_per_level = 20\nmax_level = 100\n",
            "base_experience = 100\nlevel_multiplier = 1.1\n",
            "[Exponential_Values]\nunknown = 1\n",
        ] {
            assert!(
                toml::from_str::<ExperienceConfig>(legacy).is_err(),
                "{legacy}"
            );
        }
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
            "base_experience = 1020\nexperience_per_level = 20\nmax_level = 100\n",
            "base_experience = 100\nlevel_multiplier = 1.1\n",
            "[Exponential_Values]\nmultiplier = -0.1\n",
            "[Exponential_Values]\nbase = 0\n",
        ] {
            fs::write(&path, invalid).unwrap();
            let config = ExperienceConfig::load(&path).unwrap();
            assert_eq!(config.exponential_values.multiplier, 0.1);
            assert_eq!(config.exponential_values.exponent, 1.80);
            assert_eq!(config.exponential_values.base, 2000.0);
            assert_eq!(config.max_level(), 100);
            assert_eq!(fs::read_to_string(&path).unwrap(), DEFAULT_EXPERIENCE);
            let backup = path.with_added_extension("bak");
            assert_eq!(fs::read_to_string(&backup).unwrap(), invalid);
            fs::remove_file(backup).unwrap();
        }

        fs::remove_file(&path).unwrap();
    }

    #[test]
    fn advances_exponentially_and_caps_at_max_level() {
        let config = ExperienceConfig::default();

        assert_eq!(
            config.advance(1, 1999),
            Progress {
                level: 1,
                experience: 1999
            }
        );
        assert_eq!(
            config.advance(1, 2000 + 2000 + 5),
            Progress {
                level: 3,
                experience: 5
            }
        );

        let total_to_max: u64 = (1..100)
            .map(|level| u64::from(config.required_experience(level)))
            .sum();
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
            config.progress_at_level(1, 2500),
            Progress {
                level: 1,
                experience: 1999
            }
        );
        assert_eq!(
            config.progress_at_level(1, 2000),
            Progress {
                level: 1,
                experience: 1999
            }
        );
        assert_eq!(
            config.progress_at_level(3, 2000),
            Progress {
                level: 3,
                experience: 2000
            }
        );
        assert_eq!(
            config.progress_at_level(3, 2001),
            Progress {
                level: 3,
                experience: 2000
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

    #[test]
    #[ignore]
    #[allow(clippy::print_stdout)]
    fn bench_300ccu_experience_math() {
        use std::hint::black_box;
        use std::time::Instant;

        let config = ExperienceConfig::default();
        let start = Instant::now();
        let mut acc = 0u64;
        for i in 0u32..200_000 {
            let level = (i % 99) + 1;
            let p = config.advance(level, u64::from(i % 2500));
            let req = config.required_experience(p.level);
            acc = acc.wrapping_add(u64::from(p.experience) + u64::from(req));
        }
        black_box(acc);
        println!("[BENCH] experience_200k_advance+req: {:?}", start.elapsed());
    }
}
