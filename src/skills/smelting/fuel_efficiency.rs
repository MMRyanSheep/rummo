use super::config::FuelEfficiencyConfig;

const BASE_MULTIPLIER: f64 = 1.0;
/// Signed 16-bit short maximum used by Minecraft furnace NBT and container property sync.
pub(crate) const MAX_BURN_TIME_TICKS: u32 = i16::MAX as u32;

/// Returns the Fuel Efficiency burn-time multiplier (`>= 1.0`) for `level`.
pub(crate) fn burn_time_multiplier(config: &FuelEfficiencyConfig, level: u32) -> f64 {
    if level < config.unlock_level {
        return BASE_MULTIPLIER;
    }
    let ratio = (f64::from(level) / f64::from(config.max_level)).min(1.0);
    let multiplier =
        config.min_multiplier + (config.max_multiplier - config.min_multiplier) * ratio;
    multiplier.clamp(BASE_MULTIPLIER, config.max_multiplier)
}

/// Returns the adjusted burn time in ticks, clamped to `MAX_BURN_TIME_TICKS`.
pub(crate) fn adjusted_burn_time(
    config: &FuelEfficiencyConfig,
    level: u32,
    base_burn_time: u32,
) -> u32 {
    if base_burn_time == 0 {
        return 0;
    }
    let multiplier = burn_time_multiplier(config, level);
    if multiplier <= BASE_MULTIPLIER {
        return base_burn_time;
    }
    let capped_base = base_burn_time.min(MAX_BURN_TIME_TICKS);
    let base = f64::from(capped_base);
    (base * multiplier)
        .round()
        .clamp(base, f64::from(MAX_BURN_TIME_TICKS)) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    const COAL_BURN_TICKS: u32 = 1600;
    const LAVA_BURN_TICKS: u32 = 20_000;

    #[test]
    fn keeps_base_burn_time_below_unlock_level() {
        let config = FuelEfficiencyConfig::default();
        for level in [0, 1, 9] {
            assert_eq!(burn_time_multiplier(&config, level), 1.0);
            assert_eq!(
                adjusted_burn_time(&config, level, COAL_BURN_TICKS),
                COAL_BURN_TICKS
            );
        }
    }

    #[test]
    fn scales_burn_time_linearly_and_clamps_to_i16_max() {
        let config = FuelEfficiencyConfig::default();
        assert!((burn_time_multiplier(&config, 10) - 1.3).abs() < 1e-9);
        assert!((burn_time_multiplier(&config, 50) - 2.5).abs() < 1e-9);
        assert!((burn_time_multiplier(&config, 100) - 4.0).abs() < 1e-9);
        assert!((burn_time_multiplier(&config, 150) - 4.0).abs() < 1e-9);

        assert_eq!(adjusted_burn_time(&config, 10, COAL_BURN_TICKS), 2080);
        assert_eq!(adjusted_burn_time(&config, 50, COAL_BURN_TICKS), 4000);
        assert_eq!(adjusted_burn_time(&config, 100, COAL_BURN_TICKS), 6400);

        // Lava bucket (20,000 ticks) caps safely at 32,767 ticks.
        assert_eq!(adjusted_burn_time(&config, 10, LAVA_BURN_TICKS), 26_000);
        assert_eq!(
            adjusted_burn_time(&config, 50, LAVA_BURN_TICKS),
            MAX_BURN_TIME_TICKS
        );
        assert_eq!(
            adjusted_burn_time(&config, 100, LAVA_BURN_TICKS),
            MAX_BURN_TIME_TICKS
        );
        assert_eq!(adjusted_burn_time(&config, 100, 0), 0);
    }
}
