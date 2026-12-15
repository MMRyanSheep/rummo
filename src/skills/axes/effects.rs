pub(crate) const PVP_CRITICAL_MULTIPLIER: f32 = 1.5;
pub(crate) const PVE_CRITICAL_MULTIPLIER: f32 = 2.0;
const MAX_CRITICAL_LEVEL: u32 = 100;
const CRITICAL_ROLL_OUTCOMES: u32 = 800;
const CRITICAL_OUTCOMES_PER_LEVEL: u32 = 3;

pub(crate) fn critical_chance(level: u32) -> f64 {
    f64::from(level.min(MAX_CRITICAL_LEVEL) * CRITICAL_OUTCOMES_PER_LEVEL)
        / f64::from(CRITICAL_ROLL_OUTCOMES)
}

pub(crate) fn multiply_damage(damage: f32, target_is_player: bool, level: u32) -> f32 {
    let critical = roll_with(level, fastrand::u32(..CRITICAL_ROLL_OUTCOMES));
    match (critical, target_is_player) {
        (true, true) => damage * PVP_CRITICAL_MULTIPLIER,
        (true, false) => damage * PVE_CRITICAL_MULTIPLIER,
        (false, _) => damage,
    }
}

fn roll_with(level: u32, roll: u32) -> bool {
    roll < level.min(MAX_CRITICAL_LEVEL) * CRITICAL_OUTCOMES_PER_LEVEL
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn critical_chance_grows_linearly_to_37_5_percent_at_level_100() {
        assert!(!roll_with(0, 0));

        assert!(roll_with(1, 2));
        assert!(!roll_with(1, 3));

        assert!(roll_with(50, 149));
        assert!(!roll_with(50, 150));

        assert!(roll_with(100, 299));
        assert!(!roll_with(100, 300));
        assert!(roll_with(u32::MAX, 299));
        assert!(!roll_with(u32::MAX, 300));
    }
}
