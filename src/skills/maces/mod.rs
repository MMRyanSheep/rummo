use crate::vanilla_key;

/// Maximum per-hit damage counted toward Maces experience.
const MAX_EXPERIENCE_DAMAGE: f32 = 100.0;

pub(crate) fn is_mace(key: &str) -> bool {
    vanilla_key(key) == Some("mace")
}

/// Maces combat experience for one hit: one point per whole point of damage, capped at 100.
pub(crate) fn experience_for_damage(damage: f32) -> u32 {
    if !damage.is_finite() || damage <= 0.0 {
        return 0;
    }
    crate::skills::experience_for_damage(damage.min(MAX_EXPERIENCE_DAMAGE))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_vanilla_mace() {
        for key in ["minecraft:mace", "mace"] {
            assert!(is_mace(key), "{key}");
        }
        for key in ["minecraft:diamond_sword", "minecraft:air", "custom:mace"] {
            assert!(!is_mace(key), "{key}");
        }
    }

    #[test]
    fn caps_experience_at_maximum_damage() {
        for (damage, experience) in [
            (0.9, 0),
            (1.0, 1),
            (5.9, 5),
            (99.9, 99),
            (100.0, 100),
            (100.9, 100),
            (250.0, 100),
            (f32::MAX, 100),
            (0.0, 0),
            (-1.5, 0),
        ] {
            assert_eq!(experience_for_damage(damage), experience, "{damage}");
        }
        assert_eq!(experience_for_damage(f32::NAN), 0);
        assert_eq!(experience_for_damage(f32::INFINITY), 0);
        assert_eq!(experience_for_damage(f32::NEG_INFINITY), 0);
    }
}
