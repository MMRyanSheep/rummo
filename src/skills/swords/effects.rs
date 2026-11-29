const BONUS_LEVEL: u32 = 750;
const BONUS_DAMAGE: f32 = 2.5;
/// Levels above this one get the higher bonus.
const HIGH_BONUS_ABOVE_LEVEL: u32 = 1000;
const HIGH_BONUS_DAMAGE: f32 = 4.0;

/// Adds the sword bonus for levels 750 through 1000, and the higher one past 1000.
pub(crate) fn add_bonus_damage(damage: f32, level: u32) -> f32 {
    if level > HIGH_BONUS_ABOVE_LEVEL {
        damage + HIGH_BONUS_DAMAGE
    } else if level >= BONUS_LEVEL {
        damage + BONUS_DAMAGE
    } else {
        damage
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_a_bonus_from_level_750_and_more_past_1000() {
        for (level, damage) in [
            (1, 6.0),
            (749, 6.0),
            (750, 8.5),
            (1000, 8.5),
            (1001, 10.0),
            (u32::MAX, 10.0),
        ] {
            assert_eq!(add_bonus_damage(6.0, level), damage);
        }
    }
}
