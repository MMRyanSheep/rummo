pub(crate) mod config;
pub(crate) mod mastery;
pub(crate) mod momentum;

use crate::vanilla_key;

/// Attack charge factor used until the host API exposes weapon attack cooldown progress.
pub(crate) const FULL_ATTACK_STRENGTH: f64 = 1.0;

/// Maximum per-hit damage counted toward Spears experience.
const MAX_EXPERIENCE_DAMAGE: f32 = 100.0;
const SPEAR_EXPERIENCE_MULTIPLIER: u32 = 5;

pub(crate) fn is_spear(key: &str) -> bool {
    matches!(
        vanilla_key(key),
        Some(
            "wooden_spear"
                | "stone_spear"
                | "copper_spear"
                | "iron_spear"
                | "golden_spear"
                | "diamond_spear"
                | "netherite_spear"
        )
    )
}

/// Spears combat experience for one hit, capped at 100 damage before PvE scaling.
pub(crate) fn experience_for_damage(damage: f32, target_is_player: bool) -> u32 {
    if !damage.is_finite() || damage <= 0.0 {
        return 0;
    }
    crate::skills::experience_for_damage(damage.min(MAX_EXPERIENCE_DAMAGE), target_is_player)
        * SPEAR_EXPERIENCE_MULTIPLIER
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_all_vanilla_spears() {
        for key in [
            "minecraft:wooden_spear",
            "minecraft:stone_spear",
            "minecraft:copper_spear",
            "minecraft:iron_spear",
            "minecraft:golden_spear",
            "minecraft:diamond_spear",
            "minecraft:netherite_spear",
            "diamond_spear",
        ] {
            assert!(is_spear(key), "{key}");
        }
        for key in [
            "minecraft:diamond_sword",
            "minecraft:trident",
            "minecraft:mace",
            "minecraft:air",
            "custom:diamond_spear",
        ] {
            assert!(!is_spear(key), "{key}");
        }
    }

    #[test]
    fn caps_experience_at_maximum_damage_with_pve_scaling() {
        for (damage, pvp, pve) in [
            (0.9, 0, 0),
            (1.0, 5, 0),
            (2.0, 10, 5),
            (5.9, 25, 10),
            (99.9, 495, 245),
            (100.0, 500, 250),
            (100.9, 500, 250),
            (250.0, 500, 250),
            (f32::MAX, 500, 250),
            (0.0, 0, 0),
            (-1.5, 0, 0),
        ] {
            assert_eq!(experience_for_damage(damage, true), pvp, "pvp {damage}");
            assert_eq!(experience_for_damage(damage, false), pve, "pve {damage}");
        }
        for target_is_player in [true, false] {
            assert_eq!(experience_for_damage(f32::NAN, target_is_player), 0);
            assert_eq!(experience_for_damage(f32::INFINITY, target_is_player), 0);
            assert_eq!(
                experience_for_damage(f32::NEG_INFINITY, target_is_player),
                0
            );
        }
    }
}
