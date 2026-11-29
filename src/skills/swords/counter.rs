//! Counter attack: a player holding a sword may negate a melee hit and send it back.

const MAX_CHANCE: f64 = 0.30;
/// The chance grows linearly from level 0 up to this level, then stays.
const MAX_LEVEL: u32 = 1000;
const REFLECT_CHANCE: f64 = 0.5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Counter {
    /// The hit is negated.
    Blocked,
    /// The hit is negated and dealt back to the attacker.
    Reflected,
}

/// Rolls a counter attack for a defender with this swords level.
pub(crate) fn roll(level: u32) -> Option<Counter> {
    outcome(level, fastrand::f64(), fastrand::f64())
}

fn outcome(level: u32, counter_roll: f64, reflect_roll: f64) -> Option<Counter> {
    if counter_roll >= chance(level) {
        None
    } else if reflect_roll < REFLECT_CHANCE {
        Some(Counter::Reflected)
    } else {
        Some(Counter::Blocked)
    }
}

fn chance(level: u32) -> f64 {
    MAX_CHANCE * f64::from(level.min(MAX_LEVEL)) / f64::from(MAX_LEVEL)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chance_grows_linearly_to_30_percent_at_level_1000() {
        for (level, expected) in [(0, 0.0), (500, 0.15), (1000, 0.30), (u32::MAX, 0.30)] {
            assert!((chance(level) - expected).abs() < 1e-9);
        }
    }

    #[test]
    fn reflects_half_of_the_countered_hits() {
        assert_eq!(outcome(0, 0.0, 0.0), None);
        assert_eq!(outcome(1000, 0.31, 0.0), None);
        assert_eq!(outcome(1000, 0.29, 0.49), Some(Counter::Reflected));
        assert_eq!(outcome(1000, 0.29, 0.5), Some(Counter::Blocked));
    }
}
