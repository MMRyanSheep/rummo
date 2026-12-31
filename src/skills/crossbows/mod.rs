pub(crate) mod config;
pub(crate) mod shot_tracker;

use pumpkin_plugin_api::events::EntityDamageByEntityEvent;
use pumpkin_plugin_api::{Entity, Player};

use crate::skills::skill_manager::{SkillManager, SkillType, from_pumpkin_uuid};
use crate::vanilla_key;

use self::config::CrossbowsExperienceConfig;

const PVE_EXPERIENCE_MULTIPLIER: f64 = 0.5;

pub(crate) fn is_crossbow(key: &str) -> bool {
    vanilla_key(key) == Some("crossbow")
}

/// Returns the 3D Euclidean distance between `origin` and `target`, or `None` if any coordinate
/// or the resulting distance is non-finite.
pub(crate) fn distance_3d(origin: (f64, f64, f64), target: (f64, f64, f64)) -> Option<f64> {
    if !origin.0.is_finite()
        || !origin.1.is_finite()
        || !origin.2.is_finite()
        || !target.0.is_finite()
        || !target.1.is_finite()
        || !target.2.is_finite()
    {
        return None;
    }
    let dx = target.0 - origin.0;
    let dy = target.1 - origin.1;
    let dz = target.2 - origin.2;
    let dist = (dx * dx + dy * dy + dz * dz).sqrt();
    dist.is_finite().then_some(dist)
}

/// Converts a shot `distance` (in blocks) into the Crossbows experience multiplier in
/// `[1.0, max_distance_multiplier]`, scaling linearly from `0` to `max_distance`.
pub(crate) fn distance_multiplier(config: &CrossbowsExperienceConfig, distance: f64) -> f64 {
    if !distance.is_finite()
        || distance <= 0.0
        || !config.max_distance.is_finite()
        || config.max_distance <= 0.0
        || !config.max_distance_multiplier.is_finite()
        || config.max_distance_multiplier <= 1.0
    {
        return 1.0;
    }
    let max_distance = f64::from(config.max_distance);
    let max_mult = f64::from(config.max_distance_multiplier);
    let ratio = (distance / max_distance).min(1.0);
    1.0 + ratio * (max_mult - 1.0)
}

/// Crossbows experience awarded for one crossbow arrow hit scaled by damage, 3D distance, and
/// PvP/PvE.
pub(crate) fn experience_for_arrow_damage(
    config: &CrossbowsExperienceConfig,
    damage: f32,
    distance: f64,
    target_is_player: bool,
) -> u32 {
    if !damage.is_finite()
        || damage <= 0.0
        || !distance.is_finite()
        || distance < 0.0
        || !config.multiplier.is_finite()
        || config.multiplier <= 0.0
        || !config.max_damage.is_finite()
        || config.max_damage <= 0.0
    {
        return 0;
    }
    let dist_mult = distance_multiplier(config, distance);
    let capped = f64::from(damage.min(config.max_damage));
    let pve_scale = if target_is_player {
        1.0
    } else {
        PVE_EXPERIENCE_MULTIPLIER
    };
    let scaled = capped * f64::from(config.multiplier) * dist_mult * pve_scale;
    if !scaled.is_finite() || scaled <= 0.0 {
        return 0;
    }
    scaled.floor().min(f64::from(u32::MAX)) as u32
}

/// Awards Crossbows experience if `data.damager_id` matches a tracked crossbow shot.
///
/// Returns `true` when the projectile belongs to a tracked crossbow shot (so callers do not fall
/// through to Archery even if the hit awards 0 XP or crossed dimensions).
pub(crate) fn try_award_arrow_exp(
    shooter: &Player,
    shooter_uuid: u128,
    data: &EntityDamageByEntityEvent,
    defender_player: Option<&Player>,
    target_entity: Option<&Entity>,
    config: &CrossbowsExperienceConfig,
) -> bool {
    // FIXME(pumpkin-upstream): Upstream Pumpkin's player `CrossbowItem` does not fire
    // `EntityShootBowEvent` yet, so Crossbows XP will not take effect in-game until upstream wires it.
    let Some(shot) = shot_tracker::shot_for_projectile(data.damager_id, shooter_uuid) else {
        return false;
    };
    if from_pumpkin_uuid(data.target_world.get_uuid()) != shot.world_uuid {
        return true;
    }
    let target_pos = if let Some(player) = defender_player {
        player.get_position()
    } else if let Some(entity) = target_entity {
        entity.get_position()
    } else {
        return true;
    };
    let Some(distance) = distance_3d(shot.launch_pos, target_pos) else {
        return true;
    };
    let target_is_player = defender_player.is_some();
    let experience = experience_for_arrow_damage(config, data.damage, distance, target_is_player);
    if experience == 0 {
        return true;
    }
    if let Err(error) =
        SkillManager::add_exp_with_uuid(shooter, shooter_uuid, SkillType::Crossbows, experience)
    {
        tracing::error!(
            damager_id = data.damager_id,
            %error,
            "Failed to add crossbows experience"
        );
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_only_vanilla_crossbows() {
        for key in ["minecraft:crossbow", "crossbow"] {
            assert!(is_crossbow(key), "{key}");
        }
        for key in [
            "minecraft:bow",
            "bow",
            "minecraft:trident",
            "minecraft:diamond_sword",
            "minecraft:air",
            "custom:crossbow",
            "custom:bow",
        ] {
            assert!(!is_crossbow(key), "{key}");
        }
    }

    #[test]
    fn computes_3d_distance_and_rejects_non_finite_coords() {
        assert_eq!(distance_3d((0.0, 64.0, 0.0), (3.0, 68.0, 0.0)), Some(5.0));
        assert_eq!(distance_3d((1.0, 2.0, 3.0), (1.0, 2.0, 3.0)), Some(0.0));
        let diag = distance_3d((0.0, 0.0, 0.0), (3.0, 4.0, 12.0)).unwrap();
        assert!((diag - 13.0).abs() < 1e-12);

        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(distance_3d((bad, 0.0, 0.0), (0.0, 0.0, 0.0)), None);
            assert_eq!(distance_3d((0.0, 0.0, 0.0), (0.0, bad, 0.0)), None);
        }
        assert_eq!(
            distance_3d((-f64::MAX, 0.0, 0.0), (f64::MAX, 0.0, 0.0)),
            None
        );
    }

    #[test]
    fn scales_distance_multiplier_linearly_and_caps_at_50_blocks() {
        let default = CrossbowsExperienceConfig::default();

        for (dist, expected) in [
            (-5.0, 1.0),
            (0.0, 1.0),
            (10.0, 1.25),
            (20.0, 1.5),
            (40.0, 2.0),
            (50.0, 2.25),
            (75.0, 2.25),
            (500.0, 2.25),
        ] {
            let actual = distance_multiplier(&default, dist);
            assert!(
                (actual - expected).abs() < 1e-12,
                "dist={dist}: actual={actual}, expected={expected}"
            );
        }

        // Disabled distance bonus (max_distance = 0 or max_distance_multiplier = 1.0).
        let no_bonus = CrossbowsExperienceConfig {
            max_distance: 0.0,
            ..default
        };
        assert_eq!(distance_multiplier(&no_bonus, 50.0), 1.0);

        let flat = CrossbowsExperienceConfig {
            max_distance_multiplier: 1.0,
            ..default
        };
        assert_eq!(distance_multiplier(&flat, 50.0), 1.0);
    }

    #[test]
    fn calculates_crossbow_arrow_experience_from_damage_distance_and_target_kind() {
        let default = CrossbowsExperienceConfig::default();

        // Point-blank (distance = 0, 1.0x): full damage PvP, half damage PvE, capped at max_damage.
        for (damage, pvp, pve) in [
            (0.9, 0, 0),
            (1.0, 1, 0),
            (2.0, 2, 1),
            (9.0, 9, 4),
            (100.0, 100, 50),
            (250.0, 100, 50),
            (f32::MAX, 100, 50),
            (0.0, 0, 0),
            (-2.0, 0, 0),
        ] {
            assert_eq!(
                experience_for_arrow_damage(&default, damage, 0.0, true),
                pvp,
                "pvp point-blank {damage}"
            );
            assert_eq!(
                experience_for_arrow_damage(&default, damage, 0.0, false),
                pve,
                "pve point-blank {damage}"
            );
        }

        // Distance scaling: 20 blocks = 1.5x, 40 blocks = 2.0x, 50+ blocks = 2.25x.
        assert_eq!(experience_for_arrow_damage(&default, 10.0, 20.0, true), 15);
        assert_eq!(experience_for_arrow_damage(&default, 10.0, 20.0, false), 7);
        assert_eq!(experience_for_arrow_damage(&default, 10.0, 40.0, true), 20);
        assert_eq!(experience_for_arrow_damage(&default, 10.0, 40.0, false), 10);
        assert_eq!(experience_for_arrow_damage(&default, 10.0, 50.0, true), 22);
        assert_eq!(experience_for_arrow_damage(&default, 10.0, 50.0, false), 11);
        assert_eq!(experience_for_arrow_damage(&default, 10.0, 120.0, true), 22);
        assert_eq!(
            experience_for_arrow_damage(&default, 10.0, 120.0, false),
            11
        );
        assert_eq!(
            experience_for_arrow_damage(&default, 100.0, 50.0, true),
            225
        );
        assert_eq!(
            experience_for_arrow_damage(&default, 100.0, 50.0, false),
            112
        );

        // Invalid damage or distance awards 0 XP.
        for bad_dmg in [0.0, -0.5, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            for target_is_player in [true, false] {
                assert_eq!(
                    experience_for_arrow_damage(&default, bad_dmg, 20.0, target_is_player),
                    0
                );
            }
        }
        for bad_dist in [-1.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            for target_is_player in [true, false] {
                assert_eq!(
                    experience_for_arrow_damage(&default, 10.0, bad_dist, target_is_player),
                    0
                );
            }
        }

        // Tuned config and disabled multiplier.
        let tuned = CrossbowsExperienceConfig {
            multiplier: 2.0,
            max_damage: 20.0,
            max_distance: 40.0,
            max_distance_multiplier: 3.0,
        };
        // 20 blocks => 2.0x distance; capped damage 20 * 2.0 * 2.0 = 80 (PvP) / 40 (PvE).
        assert_eq!(experience_for_arrow_damage(&tuned, 50.0, 20.0, true), 80);
        assert_eq!(experience_for_arrow_damage(&tuned, 50.0, 20.0, false), 40);

        let disabled = CrossbowsExperienceConfig {
            multiplier: 0.0,
            ..default
        };
        assert_eq!(experience_for_arrow_damage(&disabled, 10.0, 50.0, true), 0);
    }
}
