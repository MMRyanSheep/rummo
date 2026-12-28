use std::time::Duration;

use serde::{Deserialize, Deserializer, de};

use crate::skills::skill_manager::SkillType;

const DURATION_LEVEL_DIVISOR: u32 = 3;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawAbilityDefinition {
    #[serde(deserialize_with = "deserialize_parent_skill")]
    parent_skill: SkillType,
    unlock_level: u32,
    #[serde(deserialize_with = "deserialize_duration")]
    base_cooldown: Duration,
    #[serde(deserialize_with = "deserialize_duration")]
    cooldown_per_level: Duration,
    #[serde(deserialize_with = "deserialize_duration")]
    min_cooldown: Duration,
    #[serde(deserialize_with = "deserialize_duration")]
    base_duration: Duration,
}

#[derive(Deserialize)]
#[serde(from = "RawAbilityDefinition")]
pub(crate) struct AbilityDefinition {
    pub(crate) parent_skill: SkillType,
    pub(crate) unlock_level: u32,
    pub(crate) base_cooldown: Duration,
    pub(crate) cooldown_per_level: Duration,
    pub(crate) min_cooldown: Duration,
    pub(crate) base_duration: Duration,
    toggle_level: Option<u32>,
}

impl From<RawAbilityDefinition> for AbilityDefinition {
    fn from(raw: RawAbilityDefinition) -> Self {
        let mut definition = Self {
            parent_skill: raw.parent_skill,
            unlock_level: raw.unlock_level,
            base_cooldown: raw.base_cooldown,
            cooldown_per_level: raw.cooldown_per_level,
            min_cooldown: raw.min_cooldown,
            base_duration: raw.base_duration,
            toggle_level: None,
        };
        definition.toggle_level = definition.compute_toggle_level();
        definition
    }
}

impl AbilityDefinition {
    pub(crate) fn duration_at_level(&self, level: u32) -> Duration {
        self.base_duration.saturating_mul(level) / DURATION_LEVEL_DIVISOR
    }

    pub(crate) fn cooldown_at_level(&self, level: u32) -> Duration {
        let reduction = self.cooldown_per_level.saturating_mul(level);
        self.base_cooldown
            .saturating_sub(reduction)
            .max(self.min_cooldown)
    }

    /// Whether the ability is unlocked at `level`.
    pub(crate) fn is_unlocked(&self, level: u32) -> bool {
        level >= self.unlock_level
    }

    pub(crate) fn toggle_level(&self) -> Option<u32> {
        self.toggle_level
    }

    /// Whether the ability runs in toggle mode at `level` (unlocked and duration exceeds cooldown).
    pub(crate) fn is_toggle_mode(&self, level: u32) -> bool {
        self.toggle_level
            .is_some_and(|threshold| level >= threshold)
    }

    /// Precomputes the lowest unlocked skill level whose duration exceeds its cooldown.
    fn compute_toggle_level(&self) -> Option<u32> {
        if self.duration_at_level(u32::MAX) <= self.cooldown_at_level(u32::MAX) {
            return None;
        }
        let mut low = self.unlock_level.max(1);
        let mut high = u32::MAX;
        while low < high {
            let mid = low + (high - low) / 2;
            if self.duration_at_level(mid) > self.cooldown_at_level(mid) {
                high = mid;
            } else {
                low = mid + 1;
            }
        }
        Some(low)
    }
}

fn deserialize_parent_skill<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<SkillType, D::Error> {
    let id = String::deserialize(deserializer)?;
    SkillType::from_id(&id).ok_or_else(|| de::Error::custom(format!("Unknown parent_skill `{id}`")))
}

fn deserialize_duration<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Duration, D::Error> {
    let seconds = f64::deserialize(deserializer)?;
    Duration::try_from_secs_f64(seconds).map_err(de::Error::custom)
}
