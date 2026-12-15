pub(crate) const BONUS_LEVEL: u32 = 75;
const BONUS_DAMAGE: f32 = 2.5;
pub(crate) const HIGH_BONUS_LEVEL: u32 = 100;
const HIGH_BONUS_DAMAGE: f32 = 4.0;

/// Flat sword bonus damage for `level`: +2.5 from level 75, +4.0 from level 100.
pub(crate) fn bonus_damage(level: u32) -> f32 {
    if level >= HIGH_BONUS_LEVEL {
        HIGH_BONUS_DAMAGE
    } else if level >= BONUS_LEVEL {
        BONUS_DAMAGE
    } else {
        0.0
    }
}

/// Adds the sword bonus for levels 75 through 99, and the higher one from level 100.
pub(crate) fn add_bonus_damage(damage: f32, level: u32) -> f32 {
    damage + bonus_damage(level)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_a_bonus_from_level_75_and_more_at_level_100() {
        for (level, damage) in [
            (1, 6.0),
            (74, 6.0),
            (75, 8.5),
            (99, 8.5),
            (100, 10.0),
            (u32::MAX, 10.0),
        ] {
            assert_eq!(add_bonus_damage(6.0, level), damage);
        }
    }
}
