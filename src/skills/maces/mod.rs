pub(crate) mod config;
pub(crate) mod cripple;
pub(crate) mod crush;

use crate::vanilla_key;

/// Maximum per-hit damage counted toward Maces experience.
const MAX_EXPERIENCE_DAMAGE: f32 = 100.0;

pub(crate) fn is_mace(key: &str) -> bool {
    vanilla_key(key) == Some("mace")
}

/// Maces combat experience for one hit, capped at 100 damage before PvE scaling.
pub(crate) fn experience_for_damage(damage: f32, target_is_player: bool) -> u32 {
    if !damage.is_finite() || damage <= 0.0 {
        return 0;
    }
    crate::skills::experience_for_damage(damage.min(MAX_EXPERIENCE_DAMAGE), target_is_player)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_vanilla_mace() {
        for key in ["minecraft:mace", "mace"] {
            assert!(is_mace(key), "{key}");
        }
        for key in ["minecraft:diamond_sword", "minecraft:air", "custom:mace"] {
            assert!(!is_mace(key), "{key}");
        }
    }

    #[test]
    fn caps_experience_at_maximum_damage_with_pve_scaling() {
        for (damage, pvp, pve) in [
            (0.9, 0, 0),
            (1.0, 1, 0),
            (2.0, 2, 1),
            (5.9, 5, 2),
            (99.9, 99, 49),
            (100.0, 100, 50),
            (100.9, 100, 50),
            (250.0, 100, 50),
            (f32::MAX, 100, 50),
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
