//! Spear Mastery: flat bonus damage on spear hits scaling linearly with level and PvP multiplier.

use super::config::SpearMasteryConfig;

/// Flat Spear Mastery bonus damage for `level`, scaled by `attack_strength` (clamped to `0.0..=1.0`)
/// and `pvp_multiplier` against players.
pub(crate) fn bonus_damage(
    config: &SpearMasteryConfig,
    level: u32,
    target_is_player: bool,
    attack_strength: f64,
) -> f32 {
    if level < config.unlock_level || !attack_strength.is_finite() || attack_strength <= 0.0 {
        return 0.0;
    }
    let base = (f64::from(config.base_damage)
        + f64::from(level - config.unlock_level) * f64::from(config.damage_multiplier))
    .min(f64::from(config.max_damage));
    let scaled = (base * attack_strength.clamp(0.0, 1.0)) as f32;
    if target_is_player {
        scaled * config.pvp_multiplier
    } else {
        scaled
    }
}

/// Adds Spear Mastery bonus damage to a spear hit.
pub(crate) fn add_bonus_damage(
    config: &SpearMasteryConfig,
    damage: f32,
    level: u32,
    target_is_player: bool,
    attack_strength: f64,
) -> f32 {
    damage + bonus_damage(config, level, target_is_player, attack_strength)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skills::spears::FULL_ATTACK_STRENGTH;

    #[test]
    fn scales_linearly_from_unlock_level_to_cap_with_pvp_multiplier() {
        let config = SpearMasteryConfig::default();
        for (level, expected_pve, expected_pvp) in [
            (0, 0.0, 0.0),
            (1, 0.0, 0.0),
            (4, 0.0, 0.0),
            (5, 0.4, 0.2),
            (50, 1.75, 0.875),
            (98, 3.19, 1.595),
            (99, 3.2, 1.6),
            (100, 3.2, 1.6),
            (u32::MAX, 3.2, 1.6),
        ] {
            assert!(
                (bonus_damage(&config, level, false, FULL_ATTACK_STRENGTH) - expected_pve).abs()
                    < 1e-5,
                "pve level {level}"
            );
            assert!(
                (bonus_damage(&config, level, true, FULL_ATTACK_STRENGTH) - expected_pvp).abs()
                    < 1e-5,
                "pvp level {level}"
            );
        }
        assert!(
            (add_bonus_damage(&config, 6.0, 100, false, FULL_ATTACK_STRENGTH) - 9.2).abs() < 1e-5
        );
        assert!(
            (add_bonus_damage(&config, 6.0, 100, true, FULL_ATTACK_STRENGTH) - 7.6).abs() < 1e-5
        );
    }

    #[test]
    fn scales_bonus_damage_by_attack_strength() {
        let config = SpearMasteryConfig::default();
        assert_eq!(bonus_damage(&config, 100, false, 0.0), 0.0);
        assert_eq!(bonus_damage(&config, 100, false, -0.5), 0.0);
        assert_eq!(bonus_damage(&config, 100, false, f64::NAN), 0.0);
        assert_eq!(bonus_damage(&config, 100, false, f64::INFINITY), 0.0);
        assert!((bonus_damage(&config, 100, false, 0.5) - 1.6).abs() < 1e-5);
        assert!((bonus_damage(&config, 100, true, 0.5) - 0.8).abs() < 1e-5);
        assert!((bonus_damage(&config, 100, false, 1.5) - 3.2).abs() < 1e-5);
    }
}
