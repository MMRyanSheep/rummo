const BASE_BONUS_DAMAGE: f32 = 1.0;
const BONUS_DAMAGE_PER_STEP: f32 = 0.5;
const LEVELS_PER_STEP: u32 = 5;
const MAX_BONUS_LEVEL: u32 = 100;

/// Flat unarmed bonus damage, growing every 5 levels up to level 100.
pub(crate) fn bonus_damage(level: u32) -> f32 {
    let steps = level.min(MAX_BONUS_LEVEL) / LEVELS_PER_STEP;
    BASE_BONUS_DAMAGE + steps as f32 * BONUS_DAMAGE_PER_STEP
}

/// Adds the unarmed bonus, which grows every 5 levels up to level 100.
pub(crate) fn add_bonus_damage(damage: f32, level: u32) -> f32 {
    damage + bonus_damage(level)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_half_a_point_every_five_levels() {
        for (level, damage) in [
            (1, 2.0),
            (4, 2.0),
            (5, 2.5),
            (9, 2.5),
            (10, 3.0),
            (50, 7.0),
            (100, 12.0),
            (u32::MAX, 12.0),
        ] {
            assert_eq!(add_bonus_damage(1.0, level), damage);
        }
    }
}
