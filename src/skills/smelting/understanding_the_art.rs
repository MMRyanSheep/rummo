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
pub(crate) fn boosted_exp(config: &UnderstandingTheArtConfig, level: u32, base_exp: f32) -> f32 {
    if !base_exp.is_finite() || base_exp <= 0.0 {
        return base_exp;
    }
    let multiplier = exp_multiplier(config, level);
    if multiplier <= BASE_MULTIPLIER {
        return base_exp;
    }
    let base = f64::from(base_exp);
    (base * multiplier).clamp(base, f64::from(f32::MAX)) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_approx(actual: f32, expected: f32) {
        assert!(
            (actual - expected).abs() < 1e-4,
            "expected {expected}, got {actual}"
        );
    }

    #[test]
    fn scales_multiplier_linearly_and_caps_at_max_level() {
        let config = UnderstandingTheArtConfig::default();
        assert!((exp_multiplier(&config, 0) - 1.0).abs() < 1e-9);
        assert!((exp_multiplier(&config, 1) - 1.03).abs() < 1e-9);
        assert!((exp_multiplier(&config, 50) - 2.5).abs() < 1e-9);
        assert!((exp_multiplier(&config, 100) - 4.0).abs() < 1e-9);
        assert!((exp_multiplier(&config, 200) - 4.0).abs() < 1e-9);

        assert_approx(boosted_exp(&config, 1, 10.0), 10.3);
        assert_approx(boosted_exp(&config, 50, 10.0), 25.0);
        assert_approx(boosted_exp(&config, 100, 10.0), 40.0);
        assert_approx(boosted_exp(&config, 100, 0.7), 2.8);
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
        assert_approx(boosted_exp(&gated, 9, 20.0), 20.0);
        assert!((exp_multiplier(&gated, 10) - 1.3).abs() < 1e-9);
        assert_approx(boosted_exp(&gated, 10, 20.0), 26.0);

        assert_eq!(boosted_exp(&gated, 100, 0.0), 0.0);
        assert_eq!(boosted_exp(&gated, 100, -5.0), -5.0);
        assert!(boosted_exp(&gated, 100, f32::NAN).is_nan());
        assert_eq!(boosted_exp(&gated, 100, f32::INFINITY), f32::INFINITY);
        assert_eq!(boosted_exp(&gated, 100, f32::MAX), f32::MAX);
    }
}
