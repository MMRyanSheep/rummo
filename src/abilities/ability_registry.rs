use std::collections::HashMap;
use std::path::Path;

use pumpkin_plugin_api::Result;
use serde::Deserialize;

use super::ability_definition::AbilityDefinition;
use super::ability_manager::AbilityId;
use crate::config;

const DEFAULT_CONFIG: &str = include_str!("../../config/abilities.toml");

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct AbilityRegistry {
    abilities: HashMap<AbilityId, AbilityDefinition>,
}

impl AbilityRegistry {
    pub(crate) fn load(path: &Path) -> Result<Self> {
        config::load(path, DEFAULT_CONFIG, |mut registry: Self| {
            let defaults: Self = toml::from_str(DEFAULT_CONFIG)
                .map_err(|error| format!("Cannot parse default abilities config: {error}"))?;
            registry.merge_defaults(defaults);
            registry.validate()?;
            Ok(registry)
        })
    }

    fn merge_defaults(&mut self, defaults: Self) {
        for (id, definition) in defaults.abilities {
            self.abilities.entry(id).or_insert(definition);
        }
    }

    pub(crate) fn get(&self, ability_id: AbilityId) -> Option<&AbilityDefinition> {
        self.abilities.get(&ability_id)
    }

    fn validate(&self) -> Result<()> {
        for (id, definition) in &self.abilities {
            if definition.unlock_level == 0 {
                return Err(format!(
                    "Invalid settings for {id:?}: unlock_level must be at least 1"
                ));
            }
            if definition.base_duration.is_zero() {
                return Err(format!(
                    "Invalid settings for {id:?}: base_duration must be positive"
                ));
            }
            if definition.min_cooldown > definition.base_cooldown {
                return Err(format!(
                    "Invalid settings for {id:?}: min_cooldown must not exceed base_cooldown"
                ));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::skills::skill_manager::SkillType;

    #[test]
    fn registers_super_breaker_from_the_default_config() {
        let registry: AbilityRegistry = toml::from_str(DEFAULT_CONFIG).unwrap();
        registry.validate().unwrap();
        let definition = registry.get(AbilityId::SuperBreaker).unwrap();

        assert_eq!(definition.parent_skill, SkillType::Mining);
        assert_eq!(definition.unlock_level, 10);
        assert_eq!(definition.base_cooldown, Duration::from_secs(120));
        assert_eq!(definition.cooldown_per_level, Duration::from_millis(900));
        assert_eq!(definition.min_cooldown, Duration::from_secs(30));
        assert_eq!(definition.base_duration, Duration::from_secs(4));
        assert_eq!(definition.toggle_level(), Some(54));
    }

    #[test]
    fn registers_berserk_from_the_default_config() {
        let registry: AbilityRegistry = toml::from_str(DEFAULT_CONFIG).unwrap();
        let definition = registry.get(AbilityId::Berserk).unwrap();

        assert_eq!(definition.parent_skill, SkillType::Unarmed);
        assert_eq!(definition.unlock_level, 10);
        assert_eq!(definition.base_duration, Duration::from_secs(5));
        assert_eq!(definition.toggle_level(), Some(47));
    }

    #[test]
    fn registers_tree_feller_from_the_default_config() {
        let registry: AbilityRegistry = toml::from_str(DEFAULT_CONFIG).unwrap();
        registry.validate().unwrap();
        let definition = registry.get(AbilityId::TreeFeller).unwrap();

        assert_eq!(definition.parent_skill, SkillType::Woodcutting);
        assert_eq!(definition.unlock_level, 10);
        assert_eq!(definition.base_cooldown, Duration::from_secs(120));
        assert_eq!(definition.cooldown_per_level, Duration::from_millis(900));
        assert_eq!(definition.min_cooldown, Duration::from_secs(30));
        assert_eq!(definition.base_duration, Duration::from_secs(5));
        assert_eq!(definition.toggle_level(), Some(47));
    }

    #[test]
    fn registers_green_terra_from_the_default_config() {
        let registry: AbilityRegistry = toml::from_str(DEFAULT_CONFIG).unwrap();
        registry.validate().unwrap();
        let definition = registry.get(AbilityId::GreenTerra).unwrap();

        assert_eq!(definition.parent_skill, SkillType::Herbalism);
        assert_eq!(definition.unlock_level, 10);
        assert_eq!(definition.base_cooldown, Duration::from_secs(120));
        assert_eq!(definition.cooldown_per_level, Duration::from_millis(900));
        assert_eq!(definition.min_cooldown, Duration::from_secs(30));
        assert_eq!(definition.base_duration, Duration::from_secs(5));
        assert_eq!(definition.toggle_level(), Some(47));
    }

    #[test]
    fn registers_giga_drill_breaker_from_the_default_config() {
        let registry: AbilityRegistry = toml::from_str(DEFAULT_CONFIG).unwrap();
        registry.validate().unwrap();
        let definition = registry.get(AbilityId::GigaDrillBreaker).unwrap();

        assert_eq!(definition.parent_skill, SkillType::Excavation);
        assert_eq!(definition.unlock_level, 10);
        assert_eq!(definition.base_cooldown, Duration::from_secs(120));
        assert_eq!(definition.cooldown_per_level, Duration::from_millis(900));
        assert_eq!(definition.min_cooldown, Duration::from_secs(30));
        assert_eq!(definition.base_duration, Duration::from_secs(4));
        assert_eq!(definition.toggle_level(), Some(54));
    }

    #[test]
    fn scales_duration_by_level_and_precomputes_toggle_thresholds() {
        let registry: AbilityRegistry = toml::from_str(DEFAULT_CONFIG).unwrap();

        let super_breaker = registry.get(AbilityId::SuperBreaker).unwrap();
        assert_eq!(
            super_breaker.duration_at_level(1),
            Duration::from_secs(4) / 3
        );
        assert_eq!(super_breaker.duration_at_level(3), Duration::from_secs(4));
        assert_eq!(
            super_breaker.duration_at_level(10),
            Duration::from_secs(40) / 3
        );
        assert_eq!(super_breaker.duration_at_level(54), Duration::from_secs(72));
        assert_eq!(
            super_breaker.duration_at_level(100),
            Duration::from_secs(400) / 3
        );
        assert!(!super_breaker.is_toggle_mode(53));
        assert!(super_breaker.is_toggle_mode(54));
        assert!(
            super_breaker.duration_at_level(53) <= super_breaker.cooldown_at_level(53)
                && super_breaker.duration_at_level(54) > super_breaker.cooldown_at_level(54)
        );

        let berserk = registry.get(AbilityId::Berserk).unwrap();
        assert_eq!(berserk.duration_at_level(1), Duration::from_secs(5) / 3);
        assert_eq!(berserk.duration_at_level(3), Duration::from_secs(5));
        assert!(!berserk.is_toggle_mode(46));
        assert!(berserk.is_toggle_mode(47));
        assert!(
            berserk.duration_at_level(46) <= berserk.cooldown_at_level(46)
                && berserk.duration_at_level(47) > berserk.cooldown_at_level(47)
        );
    }

    #[test]
    fn handles_immediate_and_unreachable_toggle_thresholds() {
        let immediate = r#"
[abilities.super_breaker]
parent_skill = "mining"
unlock_level = 1
base_cooldown = 10.0
cooldown_per_level = 0.0
min_cooldown = 10.0
base_duration = 31.0
"#;
        let registry: AbilityRegistry = toml::from_str(immediate).unwrap();
        let definition = registry.get(AbilityId::SuperBreaker).unwrap();
        assert_eq!(definition.toggle_level(), Some(1));
        assert!(definition.is_toggle_mode(1));

        let unreachable = r#"
[abilities.super_breaker]
parent_skill = "mining"
unlock_level = 1
base_cooldown = 1000.0
cooldown_per_level = 0.0
min_cooldown = 1000.0
base_duration = 0.000000001
"#;
        let registry: AbilityRegistry = toml::from_str(unreachable).unwrap();
        let definition = registry.get(AbilityId::SuperBreaker).unwrap();
        assert_eq!(definition.toggle_level(), None);
        assert!(!definition.is_toggle_mode(u32::MAX));

        let locked_past_toggle = r#"
[abilities.super_breaker]
parent_skill = "mining"
unlock_level = 60
base_cooldown = 120.0
cooldown_per_level = 0.9
min_cooldown = 30.0
base_duration = 4.0
"#;
        let registry: AbilityRegistry = toml::from_str(locked_past_toggle).unwrap();
        let definition = registry.get(AbilityId::SuperBreaker).unwrap();
        assert!(!definition.is_unlocked(59));
        assert!(definition.is_unlocked(60));
        assert_eq!(definition.toggle_level(), Some(60));
        assert!(!definition.is_toggle_mode(59));
        assert!(definition.is_toggle_mode(60));
    }

    #[test]
    fn loads_fractional_cooldown_seconds_as_a_duration() {
        let contents =
            DEFAULT_CONFIG.replace("cooldown_per_level = 0.9", "cooldown_per_level = 2.5");
        let registry: AbilityRegistry = toml::from_str(&contents).unwrap();
        let definition = registry.get(AbilityId::SuperBreaker).unwrap();

        assert_eq!(definition.cooldown_per_level, Duration::from_millis(2500));
    }

    #[test]
    fn fills_missing_abilities_from_defaults_without_overriding_existing_ones() {
        let partial = r#"
[abilities.super_breaker]
parent_skill = "mining"
unlock_level = 10
base_cooldown = 90.0
cooldown_per_level = 1.0
min_cooldown = 20.0
base_duration = 6.0
"#;
        let mut registry: AbilityRegistry = toml::from_str(partial).unwrap();
        let defaults: AbilityRegistry = toml::from_str(DEFAULT_CONFIG).unwrap();
        registry.merge_defaults(defaults);
        registry.validate().unwrap();

        let super_breaker = registry.get(AbilityId::SuperBreaker).unwrap();
        assert_eq!(super_breaker.base_cooldown, Duration::from_secs(90));
        assert_eq!(super_breaker.base_duration, Duration::from_secs(6));

        let tree_feller = registry.get(AbilityId::TreeFeller).unwrap();
        assert_eq!(tree_feller.parent_skill, SkillType::Woodcutting);
        assert_eq!(tree_feller.base_duration, Duration::from_secs(5));

        let green_terra = registry.get(AbilityId::GreenTerra).unwrap();
        assert_eq!(green_terra.parent_skill, SkillType::Herbalism);
        assert_eq!(green_terra.base_duration, Duration::from_secs(5));

        let giga_drill_breaker = registry.get(AbilityId::GigaDrillBreaker).unwrap();
        assert_eq!(giga_drill_breaker.parent_skill, SkillType::Excavation);
        assert_eq!(giga_drill_breaker.base_duration, Duration::from_secs(4));
    }

    #[test]
    fn rejects_invalid_and_legacy_ability_settings() {
        for (original, invalid, field) in [
            ("\"mining\"", "\"unknown\"", "parent_skill"),
            ("unlock_level = 10", "unlock_level = 0", "unlock_level"),
            ("120.0", "-120.0", "base_cooldown"),
            ("0.9", "inf", "cooldown_per_level"),
            ("30.0", "121.0", "min_cooldown"),
            (
                "base_duration = 4.0",
                "base_duration = 0.0",
                "base_duration",
            ),
            ("base_duration = 4.0", "duration = 4.0", "duration"),
        ] {
            let contents = DEFAULT_CONFIG.replace(original, invalid);
            let error = toml::from_str::<AbilityRegistry>(&contents)
                .map_err(|error| error.to_string())
                .and_then(|registry| registry.validate())
                .unwrap_err();
            assert!(error.contains(field), "{error}");
        }
    }

    #[test]
    fn overwrites_legacy_and_invalid_ability_config_files_with_defaults() {
        use std::fs;
        use std::time::{SystemTime, UNIX_EPOCH};

        let timestamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
        let path = std::env::temp_dir().join(format!(
            "rummo-abilities-{}-{}.toml",
            std::process::id(),
            timestamp.as_nanos()
        ));

        for invalid in [
            DEFAULT_CONFIG.replace("base_duration = 4.0", "duration = 4.0"),
            DEFAULT_CONFIG.replace("base_duration = 4.0", "base_duration = 0.0"),
        ] {
            fs::write(&path, invalid).unwrap();
            let registry = AbilityRegistry::load(&path).unwrap();
            let super_breaker = registry.get(AbilityId::SuperBreaker).unwrap();
            assert_eq!(super_breaker.base_duration, Duration::from_secs(4));
            assert_eq!(fs::read_to_string(&path).unwrap(), DEFAULT_CONFIG);
            fs::remove_file(path.with_added_extension("bak")).unwrap();
        }

        fs::remove_file(&path).unwrap();
    }
}
