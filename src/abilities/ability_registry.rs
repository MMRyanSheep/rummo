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
        let mut registry: Self = config::load(path, DEFAULT_CONFIG)?;
        let defaults: Self = toml::from_str(DEFAULT_CONFIG)
            .map_err(|error| format!("Cannot parse default abilities config: {error}"))?;
        registry.merge_defaults(defaults);
        registry
            .validate()
            .map_err(|error| format!("Cannot load {}: {error}", path.display()))?;
        Ok(registry)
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
            if definition.duration.is_zero() {
                return Err(format!(
                    "Invalid settings for {id:?}: duration must be positive"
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
    }

    #[test]
    fn registers_berserk_from_the_default_config() {
        let registry: AbilityRegistry = toml::from_str(DEFAULT_CONFIG).unwrap();
        let definition = registry.get(AbilityId::Berserk).unwrap();

        assert_eq!(definition.parent_skill, SkillType::Unarmed);
        assert_eq!(definition.duration, Duration::from_secs(5));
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
        assert_eq!(definition.duration, Duration::from_secs(5));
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
        let legacy = r#"
[abilities.super_breaker]
parent_skill = "mining"
unlock_level = 10
base_cooldown = 90.0
cooldown_per_level = 1.0
min_cooldown = 20.0
duration = 6.0
"#;
        let mut registry: AbilityRegistry = toml::from_str(legacy).unwrap();
        let defaults: AbilityRegistry = toml::from_str(DEFAULT_CONFIG).unwrap();
        registry.merge_defaults(defaults);
        registry.validate().unwrap();

        let super_breaker = registry.get(AbilityId::SuperBreaker).unwrap();
        assert_eq!(super_breaker.base_cooldown, Duration::from_secs(90));
        assert_eq!(super_breaker.duration, Duration::from_secs(6));

        let tree_feller = registry.get(AbilityId::TreeFeller).unwrap();
        assert_eq!(tree_feller.parent_skill, SkillType::Woodcutting);
        assert_eq!(tree_feller.duration, Duration::from_secs(5));
    }

    #[test]
    fn rejects_invalid_ability_settings() {
        for (original, invalid, field) in [
            ("\"mining\"", "\"unknown\"", "parent_skill"),
            ("120.0", "-120.0", "base_cooldown"),
            ("0.9", "inf", "cooldown_per_level"),
            ("30.0", "121.0", "min_cooldown"),
            ("duration = 4.0", "duration = 0.0", "duration"),
        ] {
            let contents = DEFAULT_CONFIG.replace(original, invalid);
            let error = toml::from_str::<AbilityRegistry>(&contents)
                .map_err(|error| error.to_string())
                .and_then(|registry| registry.validate())
                .unwrap_err();
            assert!(error.contains(field), "{error}");
        }
    }
}
