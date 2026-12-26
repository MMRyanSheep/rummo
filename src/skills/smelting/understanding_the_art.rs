use super::config::UnderstandingTheArtConfig;

const BASE_MULTIPLIER: f64 = 1.0;

/// Returns the Understanding the Art vanilla XP multiplier (`>= 1.0`) for `level`.
pub(crate) fn exp_multiplier(config: &UnderstandingTheArtConfig, level: u32) -> f64 {
    if level < config.unlock_level {
        return BASE_MULTIPLIER;
    }
    let ratio = (f64::from(level) / f64::from(config.max_level)).min(1.0);
    let multiplier =
        config.min_multiplier + (config.max_multiplier - config.min_multiplier) * ratio;
    multiplier.clamp(BASE_MULTIPLIER, config.max_multiplier)
}

/// Scales positive vanilla furnace XP by the player's Understanding the Art multiplier.
pub(crate) fn boosted_exp(config: &UnderstandingTheArtConfig, level: u32, base_exp: i32) -> i32 {
    if base_exp <= 0 {
        return base_exp;
    }
    let multiplier = exp_multiplier(config, level);
    if multiplier <= BASE_MULTIPLIER {
        return base_exp;
    }
    let base = f64::from(base_exp);
    (base * multiplier).round().clamp(base, f64::from(i32::MAX)) as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scales_multiplier_linearly_and_caps_at_max_level() {
        let config = UnderstandingTheArtConfig::default();
        assert!((exp_multiplier(&config, 0) - 1.0).abs() < 1e-9);
        assert!((exp_multiplier(&config, 1) - 1.03).abs() < 1e-9);
        assert!((exp_multiplier(&config, 50) - 2.5).abs() < 1e-9);
        assert!((exp_multiplier(&config, 100) - 4.0).abs() < 1e-9);
        assert!((exp_multiplier(&config, 200) - 4.0).abs() < 1e-9);

        assert_eq!(boosted_exp(&config, 1, 10), 10);
        assert_eq!(boosted_exp(&config, 50, 10), 25);
        assert_eq!(boosted_exp(&config, 100, 10), 40);
        assert_eq!(boosted_exp(&config, 100, 1), 4);
    }

    #[test]
    fn respects_unlock_level_and_clamps_extremes() {
        let gated = UnderstandingTheArtConfig {
            unlock_level: 10,
            max_level: 100,
            min_multiplier: 1.0,
            max_multiplier: 4.0,
        };
        assert_eq!(exp_multiplier(&gated, 9), 1.0);
        assert_eq!(boosted_exp(&gated, 9, 20), 20);
        assert!((exp_multiplier(&gated, 10) - 1.3).abs() < 1e-9);
        assert_eq!(boosted_exp(&gated, 10, 20), 26);

        assert_eq!(boosted_exp(&gated, 100, 0), 0);
        assert_eq!(boosted_exp(&gated, 100, -5), -5);
        assert_eq!(boosted_exp(&gated, 100, i32::MAX), i32::MAX);
    }
}
