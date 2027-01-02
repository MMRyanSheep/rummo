pub(crate) mod effects;

use crate::skills::combat::{self, MeleeHit};
use crate::skills::experience_for_damage;
use crate::skills::limit_break::{self, LimitBreakConfig};
use crate::skills::skill_manager::SkillType;
use crate::vanilla_key;

/// Limit Break (Armor Impact) configuration used by Axes melee hits.
pub(crate) const ARMOR_IMPACT: LimitBreakConfig = LimitBreakConfig {
    unlock_level: 1,
    max_level: 100,
    base_chance: 0.0,
    max_chance: 0.325,
    base_damage: 0.0,
    damage_per_level: 3.0,
};

/// Awards Axes melee experience and applies Axes hit effects, returning the updated damage.
pub(crate) async fn try_melee_hit(hit: &MeleeHit<'_>) -> f32 {
    let target_is_player = hit.target.is_player();
    let experience = experience_for_damage(hit.damage, target_is_player);
    let Some(level) = combat::award_exp_and_level(hit, SkillType::Axes, experience) else {
        return hit.damage;
    };
    let damage = effects::multiply_damage(hit.damage, target_is_player, level);
    if let Some(target) = hit.target.as_player() {
        limit_break::try_limit_break(&ARMOR_IMPACT, target, level).await;
    }
    damage
}

pub(crate) fn is_axe(key: &str) -> bool {
    matches!(
        vanilla_key(key),
        Some(
            "wooden_axe"
                | "stone_axe"
                | "copper_axe"
                | "iron_axe"
                | "golden_axe"
                | "diamond_axe"
                | "netherite_axe"
        )
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_all_vanilla_axes() {
        for key in [
            "minecraft:wooden_axe",
            "minecraft:stone_axe",
            "minecraft:copper_axe",
            "minecraft:iron_axe",
            "minecraft:golden_axe",
            "minecraft:diamond_axe",
            "minecraft:netherite_axe",
            "iron_axe",
        ] {
            assert!(is_axe(key), "{key}");
        }
        assert!(!is_axe("minecraft:diamond_pickaxe"));
        assert!(!is_axe("minecraft:diamond_sword"));
        assert!(!is_axe("custom:iron_axe"));
    }

    #[test]
    fn armor_impact_scales_to_level_100() {
        assert_eq!(limit_break::chance(&ARMOR_IMPACT, 0), 0.0);
        assert_eq!(limit_break::chance(&ARMOR_IMPACT, 1), 0.0);
        assert!((limit_break::chance(&ARMOR_IMPACT, 100) - 0.325).abs() < 1e-9);
        assert!((limit_break::chance(&ARMOR_IMPACT, u32::MAX) - 0.325).abs() < 1e-9);

        assert_eq!(limit_break::durability_loss(&ARMOR_IMPACT, 0), 0);
        assert_eq!(limit_break::durability_loss(&ARMOR_IMPACT, 1), 3);
        assert_eq!(limit_break::durability_loss(&ARMOR_IMPACT, 50), 150);
        assert_eq!(limit_break::durability_loss(&ARMOR_IMPACT, 100), 300);
        assert_eq!(limit_break::durability_loss(&ARMOR_IMPACT, u32::MAX), 300);
    }
}
