pub(crate) mod config;
pub(crate) mod shot_tracker;

use crate::vanilla_key;

use self::config::ArcheryExperienceConfig;

/// Fallback draw force when no `EntityShootBowEvent` was recorded for the shooter.
pub(crate) const DEFAULT_FORCE: f32 = 1.0;

const PVE_EXPERIENCE_MULTIPLIER: f64 = 0.5;

pub(crate) fn is_bow_weapon(key: &str) -> bool {
    matches!(vanilla_key(key), Some("bow" | "crossbow"))
}

/// Converts a recorded bow draw `force` into the Archery experience multiplier in `[0.0, 1.0]`.
pub(crate) fn force_multiplier(config: &ArcheryExperienceConfig, force: f32) -> f64 {
    if !force.is_finite() || force <= 0.0 || !config.min_force.is_finite() {
        return 0.0;
    }
    let clamped = force.clamp(0.0, 1.0);
    if clamped < config.min_force {
        return 0.0;
    }
    f64::from(clamped)
}

/// Archery experience awarded for one arrow hit scaled by damage, draw force, and PvP/PvE.
pub(crate) fn experience_for_arrow_damage(
    config: &ArcheryExperienceConfig,
    damage: f32,
    force: f32,
    target_is_player: bool,
) -> u32 {
    if !damage.is_finite()
        || damage <= 0.0
        || !config.multiplier.is_finite()
        || config.multiplier <= 0.0
        || !config.max_damage.is_finite()
        || config.max_damage <= 0.0
    {
        return 0;
    }
    let force_mult = force_multiplier(config, force);
    if force_mult <= 0.0 {
        return 0;
    }
    let capped = f64::from(damage.min(config.max_damage));
    let pve_scale = if target_is_player {
        1.0
    } else {
        PVE_EXPERIENCE_MULTIPLIER
    };
    let scaled = capped * f64::from(config.multiplier) * force_mult * pve_scale;
    if !scaled.is_finite() || scaled <= 0.0 {
        return 0;
    }
    scaled.floor().min(f64::from(u32::MAX)) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_vanilla_bows_and_crossbows() {
        for key in ["minecraft:bow", "bow", "minecraft:crossbow", "crossbow"] {
            assert!(is_bow_weapon(key), "{key}");
        }
        for key in [
            "minecraft:trident",
            "minecraft:diamond_sword",
            "minecraft:air",
            "custom:bow",
            "custom:crossbow",
        ] {
            assert!(!is_bow_weapon(key), "{key}");
        }
    }

    #[test]
    fn calculates_arrow_experience_from_damage_force_and_target_kind() {
        let default = ArcheryExperienceConfig::default();

        // Full draw (force = 1.0): full damage PvP, half damage PvE, capped at max_damage.
        for (damage, pvp, pve) in [
            (0.9, 0, 0),
            (1.0, 1, 0),
            (2.0, 2, 1),
            (6.0, 6, 3),
            (9.9, 9, 4),
            (100.0, 100, 50),
            (250.0, 100, 50),
            (f32::MAX, 100, 50),
            (0.0, 0, 0),
            (-2.0, 0, 0),
        ] {
            assert_eq!(
                experience_for_arrow_damage(&default, damage, 1.0, true),
                pvp,
                "pvp full {damage}"
            );
            assert_eq!(
                experience_for_arrow_damage(&default, damage, 1.0, false),
                pve,
                "pve full {damage}"
            );
        }

        // Partial draw scales proportionally with force; forces > 1.0 clamp to 1.0.
        assert_eq!(experience_for_arrow_damage(&default, 10.0, 0.5, true), 5);
        assert_eq!(experience_for_arrow_damage(&default, 10.0, 0.5, false), 2);
        assert_eq!(experience_for_arrow_damage(&default, 10.0, 0.25, true), 2);
        assert_eq!(experience_for_arrow_damage(&default, 10.0, 0.25, false), 1);
        assert_eq!(experience_for_arrow_damage(&default, 10.0, 1.8, true), 10);
        assert_eq!(experience_for_arrow_damage(&default, 10.0, 1.8, false), 5);

        // Non-positive or non-finite force / damage awards 0 XP.
        for bad in [0.0, -0.5, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            for target_is_player in [true, false] {
                assert_eq!(
                    experience_for_arrow_damage(&default, 10.0, bad, target_is_player),
                    0
                );
                assert_eq!(
                    experience_for_arrow_damage(&default, bad, 1.0, target_is_player),
                    0
                );
            }
        }

        // Custom multiplier, cap, and minimum draw force threshold.
        let tuned = ArcheryExperienceConfig {
            multiplier: 2.0,
            max_damage: 20.0,
            min_force: 0.5,
        };
        assert_eq!(experience_for_arrow_damage(&tuned, 10.0, 0.49, true), 0);
        assert_eq!(experience_for_arrow_damage(&tuned, 10.0, 0.5, true), 10);
        assert_eq!(experience_for_arrow_damage(&tuned, 10.0, 0.5, false), 5);
        assert_eq!(experience_for_arrow_damage(&tuned, 50.0, 1.0, true), 40);
        assert_eq!(experience_for_arrow_damage(&tuned, 50.0, 1.0, false), 20);

        let disabled = ArcheryExperienceConfig {
            multiplier: 0.0,
            max_damage: 100.0,
            min_force: 0.0,
        };
        assert_eq!(experience_for_arrow_damage(&disabled, 10.0, 1.0, true), 0);
    }
}
