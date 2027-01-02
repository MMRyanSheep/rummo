pub(crate) mod config;
pub(crate) mod cripple;
pub(crate) mod crush;

use self::config::MacesConfig;
use crate::keys::RegistryKey;
use crate::skills::combat::{self, CombatTarget, MeleeHit};
use crate::skills::skill_manager::SkillType;

/// Awards Maces melee experience and applies Maces hit effects, returning the updated damage.
pub(crate) async fn try_melee_hit(hit: &MeleeHit<'_>, config: &MacesConfig) -> f32 {
    let target_is_player = hit.target.is_player();
    let experience = experience_for_damage(hit.damage, target_is_player);
    let Some(level) = combat::award_exp_and_level(hit, SkillType::Maces, experience) else {
        return hit.damage;
    };
    let damage = crush::add_bonus_damage(&config.crush, hit.damage, level, target_is_player);
    match &hit.target {
        CombatTarget::Player { player, .. } => {
            cripple::try_cripple_player(
                &config.cripple,
                player,
                level,
                cripple::FULL_ATTACK_STRENGTH,
            )
            .await;
        }
        CombatTarget::Living(entity) => {
            if let Some(target) = entity.as_living() {
                cripple::try_cripple_living(
                    &config.cripple,
                    &target,
                    level,
                    cripple::FULL_ATTACK_STRENGTH,
                )
                .await;
            }
        }
    }
    damage
}

/// Maximum per-hit damage counted toward Maces experience.
const MAX_EXPERIENCE_DAMAGE: f32 = 100.0;

pub(crate) fn is_mace<'a>(key: impl Into<RegistryKey<'a>>) -> bool {
    key.into().vanilla() == Some("mace")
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
