const MAX_FALL_DAMAGE: f32 = 20.0;
const FALL_EXPERIENCE_PER_DAMAGE: f32 = 600.0;

/// Experience gained from taking fall damage, capped at 20 HP.
pub(crate) fn fall_damage_experience(damage: f32) -> u32 {
    if !damage.is_finite() || damage <= 0.0 {
        return 0;
    }
    (damage.min(MAX_FALL_DAMAGE) * FALL_EXPERIENCE_PER_DAMAGE).floor() as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calculates_fall_damage_experience_with_cap() {
        for (damage, experience) in [
            (1.0, 600),
            (5.0, 3000),
            (9.0, 5400),
            (13.0, 7800),
            (20.0, 12000),
            (21.0, 12000),
            (100.0, 12000),
            (0.5, 300),
            (0.0, 0),
            (-1.0, 0),
        ] {
            assert_eq!(fall_damage_experience(damage), experience);
        }
        assert_eq!(fall_damage_experience(f32::NAN), 0);
        assert_eq!(fall_damage_experience(f32::INFINITY), 0);
        assert_eq!(fall_damage_experience(f32::NEG_INFINITY), 0);
    }
}
