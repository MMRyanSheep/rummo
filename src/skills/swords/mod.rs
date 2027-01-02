pub(crate) mod config;
pub(crate) mod counter;
pub(crate) mod effects;
pub(crate) mod rupture_manager;

use self::config::SwordsConfig;
use crate::keys::RegistryKey;
use crate::skills::combat::{self, CombatTarget, MeleeHit};
use crate::skills::experience_for_damage;
use crate::skills::skill_manager::SkillType;

/// Awards Swords melee experience and applies Swords hit effects, returning the updated damage.
pub(crate) fn try_melee_hit(hit: &MeleeHit<'_>, config: &SwordsConfig) -> f32 {
    let experience = experience_for_damage(hit.damage, hit.target.is_player());
    let Some(level) = combat::award_exp_and_level(hit, SkillType::Swords, experience) else {
        return hit.damage;
    };
    let damage = effects::add_bonus_damage(hit.damage, level);
    if let CombatTarget::Player { uuid, .. } = &hit.target {
        rupture_manager::try_rupture(&config.rupture, *uuid, level);
    }
    damage
}

pub(crate) fn is_sword<'a>(key: impl Into<RegistryKey<'a>>) -> bool {
    matches!(
        key.into().vanilla(),
        Some(
            "wooden_sword"
                | "stone_sword"
                | "copper_sword"
                | "iron_sword"
                | "golden_sword"
                | "diamond_sword"
                | "netherite_sword"
        )
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_all_vanilla_swords() {
        for key in [
            "minecraft:wooden_sword",
            "minecraft:stone_sword",
            "minecraft:copper_sword",
            "minecraft:iron_sword",
            "minecraft:golden_sword",
            "minecraft:diamond_sword",
            "minecraft:netherite_sword",
            "diamond_sword",
        ] {
            assert!(is_sword(key), "{key}");
        }
        assert!(!is_sword("minecraft:diamond_axe"));
        assert!(!is_sword("custom:diamond_sword"));
    }
}
