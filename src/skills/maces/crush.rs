//! Crush: flat bonus damage on mace hits scaling linearly with level and PvP multiplier.

use super::config::CrushConfig;

/// Flat Crush bonus damage for `level`, scaled by `pvp_multiplier` against players.
pub(crate) fn bonus_damage(config: &CrushConfig, level: u32, target_is_player: bool) -> f32 {
    if level < config.unlock_level {
        return 0.0;
    }
    let base = (f64::from(config.base_damage)
        + f64::from(level - config.unlock_level) * f64::from(config.damage_multiplier))
    .min(f64::from(config.max_damage)) as f32;
    if target_is_player {
        base * config.pvp_multiplier
    } else {
        base
    }
}

/// Adds Crush bonus damage to a mace hit.
pub(crate) fn add_bonus_damage(
    config: &CrushConfig,
    damage: f32,
    level: u32,
    target_is_player: bool,
) -> f32 {
    damage + bonus_damage(config, level, target_is_player)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scales_linearly_from_unlock_level_to_cap_with_pvp_multiplier() {
        let config = CrushConfig::default();
        for (level, expected_pve, expected_pvp) in [
            (0, 0.0, 0.0),
            (1, 0.0, 0.0),
            (9, 0.0, 0.0),
            (10, 1.5, 0.75),
            (25, 2.0625, 1.03125),
            (50, 3.0, 1.5),
            (75, 3.9375, 1.96875),
            (90, 4.5, 2.25),
            (100, 4.5, 2.25),
            (u32::MAX, 4.5, 2.25),
        ] {
            assert!(
                (bonus_damage(&config, level, false) - expected_pve).abs() < 1e-5,
                "pve level {level}"
            );
            assert!(
                (bonus_damage(&config, level, true) - expected_pvp).abs() < 1e-5,
                "pvp level {level}"
            );
        }
        assert!((add_bonus_damage(&config, 6.0, 90, false) - 10.5).abs() < 1e-5);
        assert!((add_bonus_damage(&config, 6.0, 90, true) - 8.25).abs() < 1e-5);
    }
}
