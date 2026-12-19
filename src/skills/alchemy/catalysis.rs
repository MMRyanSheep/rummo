use super::config::CatalysisConfig;

const BASE_SPEED: f64 = 1.0;

/// Returns the Catalysis brewing speed multiplier (`>= 1.0`) for `level`.
pub(crate) fn speed_multiplier(config: &CatalysisConfig, level: u32) -> f64 {
    if level < config.unlock_level {
        return BASE_SPEED;
    }
    let ratio = (f64::from(level) / f64::from(config.max_level)).min(1.0);
    let speed = config.min_speed + (config.max_speed - config.min_speed) * ratio;
    speed.clamp(BASE_SPEED, config.max_speed)
}

/// Returns the adjusted brewing time in ticks (`1..=base_brewing_time`).
pub(crate) fn adjusted_brew_time(
    config: &CatalysisConfig,
    level: u32,
    base_brewing_time: i32,
) -> i32 {
    if base_brewing_time <= 1 {
        return base_brewing_time;
    }
    let speed = speed_multiplier(config, level);
    if speed <= BASE_SPEED {
        return base_brewing_time;
    }
    let base = f64::from(base_brewing_time);
    (base / speed).round().clamp(1.0, base) as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    const VANILLA_BREW_TICKS: i32 = 20 * 20;

    #[test]
    fn keeps_base_speed_below_unlock_level() {
        let config = CatalysisConfig::default();
        for level in [0, 1, 9] {
            assert_eq!(speed_multiplier(&config, level), 1.0);
            assert_eq!(
                adjusted_brew_time(&config, level, VANILLA_BREW_TICKS),
                VANILLA_BREW_TICKS
            );
        }
    }

    #[test]
    fn scales_speed_linearly_and_caps_at_max_level() {
        let config = CatalysisConfig::default();
        assert!((speed_multiplier(&config, 10) - 1.3).abs() < 1e-9);
        assert!((speed_multiplier(&config, 50) - 2.5).abs() < 1e-9);
        assert!((speed_multiplier(&config, 100) - 4.0).abs() < 1e-9);
        assert!((speed_multiplier(&config, 150) - 4.0).abs() < 1e-9);

        assert_eq!(adjusted_brew_time(&config, 10, VANILLA_BREW_TICKS), 308);
        assert_eq!(adjusted_brew_time(&config, 50, VANILLA_BREW_TICKS), 160);
        assert_eq!(adjusted_brew_time(&config, 100, VANILLA_BREW_TICKS), 100);
        assert_eq!(adjusted_brew_time(&config, 150, VANILLA_BREW_TICKS), 100);
    }

    #[test]
    fn clamps_adjusted_brew_time_to_safe_bounds() {
        let extreme = CatalysisConfig {
            unlock_level: 1,
            max_level: 10,
            min_speed: 1.0,
            max_speed: 10_000.0,
        };
        assert_eq!(adjusted_brew_time(&extreme, 10, VANILLA_BREW_TICKS), 1);
        assert_eq!(adjusted_brew_time(&extreme, 10, 1), 1);
        assert_eq!(adjusted_brew_time(&extreme, 10, 0), 0);
        assert_eq!(adjusted_brew_time(&extreme, 10, -5), -5);

        let flat = CatalysisConfig {
            unlock_level: 1,
            max_level: 1,
            min_speed: 1.0,
            max_speed: 1.0,
        };
        assert_eq!(speed_multiplier(&flat, 1), 1.0);
        assert_eq!(
            adjusted_brew_time(&flat, 1, VANILLA_BREW_TICKS),
            VANILLA_BREW_TICKS
        );
    }
}
