pub(crate) mod config;
pub(crate) mod mastery;
pub(crate) mod momentum;

use self::config::SpearsConfig;
use crate::keys::RegistryKey;
use crate::skills::combat::{self, MeleeHit};
use crate::skills::skill_manager::SkillType;

/// Awards Spears melee experience and applies Spears hit effects, returning the updated damage.
pub(crate) async fn try_melee_hit(hit: &MeleeHit<'_>, config: &SpearsConfig) -> f32 {
    let target_is_player = hit.target.is_player();
    let experience = experience_for_damage(hit.damage, target_is_player);
    let Some(level) = combat::award_exp_and_level(hit, SkillType::Spears, experience) else {
        return hit.damage;
    };
    let damage = mastery::add_bonus_damage(
        &config.spear_mastery,
        hit.damage,
        level,
        target_is_player,
        FULL_ATTACK_STRENGTH,
    );
    momentum::try_apply_momentum(&config.momentum, hit.attacker, level, FULL_ATTACK_STRENGTH).await;
    damage
}

/// Attack charge factor used until the host API exposes weapon attack cooldown progress.
pub(crate) const FULL_ATTACK_STRENGTH: f64 = 1.0;

/// Maximum per-hit damage counted toward Spears experience.
const MAX_EXPERIENCE_DAMAGE: f32 = 100.0;
const SPEAR_EXPERIENCE_MULTIPLIER: u32 = 5;

pub(crate) fn is_spear<'a>(key: impl Into<RegistryKey<'a>>) -> bool {
    matches!(
        key.into().vanilla(),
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

    #[test]
    #[ignore]
    #[allow(clippy::print_stdout)]
    fn bench_300ccu_spears_combat() {
        use std::hint::black_box;
        use std::time::Instant;

        let config = config::SpearsConfig::default();
        let weapons = [
            "minecraft:iron_spear",
            "minecraft:diamond_spear",
            "minecraft:netherite_spear",
            "minecraft:diamond_sword",
            "minecraft:trident",
        ];

        let start = Instant::now();
        let mut acc = 0.0f64;
        for i in 0u32..100_000 {
            let weapon = weapons[(i as usize) % weapons.len()];
            if !is_spear(weapon) {
                continue;
            }
            let level = (i % 100) + 1;
            let is_pvp = i % 3 == 0;
            let strength = if i % 4 == 0 {
                0.75
            } else {
                FULL_ATTACK_STRENGTH
            };
            let dmg =
                mastery::add_bonus_damage(&config.spear_mastery, 7.0, level, is_pvp, strength);
            let exp = experience_for_damage(dmg, is_pvp);
            let mom_chance = momentum::chance(&config.momentum, level, strength);
            let dur = momentum::effect_for_level(&config.momentum, level).map_or(0, |e| e.duration);
            acc += f64::from(dmg) + f64::from(exp) + mom_chance + f64::from(dur);
        }
        black_box(acc);
        println!(
            "[BENCH] spears_combat_300ccu_100k_hits: {:?}",
            start.elapsed()
        );
    }
}
