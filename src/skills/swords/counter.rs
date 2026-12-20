//! Counter attack: a player holding a sword may negate a melee hit and send it back.

use super::config::CounterConfig;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Counter {
    /// The hit is negated.
    Blocked,
    /// The hit is negated and dealt back to the attacker.
    Reflected,
}

/// Rolls a counter attack for a defender with this swords level.
pub(crate) fn roll(config: &CounterConfig, level: u32) -> Option<Counter> {
    let counter_chance = chance(config, level);
    let counter_roll = fastrand::f64();
    if counter_roll >= counter_chance {
        return None;
    }
    outcome(
        counter_chance,
        config.reflect_chance,
        counter_roll,
        fastrand::f64(),
    )
}

fn outcome(
    chance: f64,
    reflect_chance: f64,
    counter_roll: f64,
    reflect_roll: f64,
) -> Option<Counter> {
    if counter_roll >= chance {
        None
    } else if reflect_roll < reflect_chance {
        Some(Counter::Reflected)
    } else {
        Some(Counter::Blocked)
    }
}

/// Grows linearly from 0 at level 0 up to the configured level, then stays.
pub(crate) fn chance(config: &CounterConfig, level: u32) -> f64 {
    config.max_chance * f64::from(level.min(config.max_level)) / f64::from(config.max_level)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chance_grows_linearly_to_30_percent_at_level_100() {
        for (level, expected) in [(0, 0.0), (50, 0.15), (100, 0.30), (u32::MAX, 0.30)] {
            assert!((chance(&CounterConfig::default(), level) - expected).abs() < 1e-9);
        }
    }

    #[test]
    fn reflects_countered_hits_by_the_reflect_chance() {
        assert_eq!(outcome(0.0, 0.5, 0.0, 0.0), None);
        assert_eq!(outcome(0.3, 0.5, 0.31, 0.0), None);
        assert_eq!(outcome(0.3, 0.5, 0.29, 0.49), Some(Counter::Reflected));
        assert_eq!(outcome(0.3, 0.5, 0.29, 0.5), Some(Counter::Blocked));
        assert_eq!(outcome(0.3, 0.0, 0.29, 0.0), Some(Counter::Blocked));
    }
}
