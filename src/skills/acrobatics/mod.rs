use pumpkin_plugin_api::DamageType;

const MAX_FALL_DAMAGE: f32 = 20.0;
const FALL_EXPERIENCE_PER_DAMAGE: f32 = 600.0;
const ROLL_MAX_LEVEL: u32 = 100;
pub(crate) const ROLL_DAMAGE_REDUCTION: f32 = 7.0;
const DODGE_MAX_LEVEL: u32 = 100;
const DODGE_ROLL_OUTCOMES: u32 = 500;

/// Chance to trigger Roll on fall damage, from 0.0 to 1.0.
pub(crate) fn roll_chance(level: u32) -> f64 {
    f64::from(level.min(ROLL_MAX_LEVEL)) / f64::from(ROLL_MAX_LEVEL)
}

/// Chance to dodge a dodgeable attack, from 0.0 to 0.2.
pub(crate) fn dodge_chance(level: u32) -> f64 {
    f64::from(level.min(DODGE_MAX_LEVEL)) / f64::from(DODGE_ROLL_OUTCOMES)
}

/// Experience gained from taking fall damage, capped at 20 HP.
pub(crate) fn fall_damage_experience(damage: f32) -> u32 {
    if !damage.is_finite() || damage <= 0.0 {
        return 0;
    }
    (damage.min(MAX_FALL_DAMAGE) * FALL_EXPERIENCE_PER_DAMAGE).floor() as u32
}

/// Rolls to reduce fall damage by 7 HP; chance grows by 1% per level up to 100% at level 100.
pub(crate) fn reduce_fall_damage(damage: f32, level: u32) -> f32 {
    reduce_fall_damage_with_roll(damage, level, fastrand::u32(..ROLL_MAX_LEVEL))
}

fn reduce_fall_damage_with_roll(damage: f32, level: u32, roll: u32) -> f32 {
    if !damage.is_finite() || damage <= 0.0 {
        return 0.0;
    }
    if roll < level.min(ROLL_MAX_LEVEL) {
        (damage - ROLL_DAMAGE_REDUCTION).max(0.0)
    } else {
        damage
    }
}

/// Only direct attacks and projectiles can be dodged. Environmental damage such as
/// `/kill`, the void, the world border, drowning or starvation must always land.
pub(crate) fn is_dodgeable(damage_type: DamageType) -> bool {
    matches!(
        damage_type,
        DamageType::PlayerAttack
            | DamageType::MobAttack
            | DamageType::MobAttackNoAggro
            | DamageType::Arrow
            | DamageType::Trident
            | DamageType::MobProjectile
            | DamageType::Thrown
            | DamageType::Spit
            | DamageType::Sting
            | DamageType::Spear
            | DamageType::MaceSmash
            | DamageType::WindCharge
            | DamageType::Fireball
            | DamageType::WitherSkull
    )
}

/// Rolls to completely dodge an attack; chance grows by 0.2% per level up to 20% at level 100.
pub(crate) fn should_dodge(level: u32) -> bool {
    should_dodge_with_roll(level, fastrand::u32(..DODGE_ROLL_OUTCOMES))
}

fn should_dodge_with_roll(level: u32, roll: u32) -> bool {
    roll < level.min(DODGE_MAX_LEVEL)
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

    #[test]
    fn reduces_fall_damage_linearly_by_level_up_to_100() {
        // Level 0 never triggers.
        assert_eq!(reduce_fall_damage_with_roll(10.0, 0, 0), 10.0);

        // Level 1: 1% chance (roll == 0 out of 0..100).
        assert_eq!(reduce_fall_damage_with_roll(10.0, 1, 0), 3.0);
        assert_eq!(reduce_fall_damage_with_roll(10.0, 1, 1), 10.0);

        // Level 25: 25% chance (0..25 out of 0..100).
        assert_eq!(reduce_fall_damage_with_roll(10.0, 25, 24), 3.0);
        assert_eq!(reduce_fall_damage_with_roll(10.0, 25, 25), 10.0);

        // Level 100 and above: 100% chance (capped at 100).
        assert_eq!(reduce_fall_damage_with_roll(10.0, 100, 99), 3.0);
        assert_eq!(reduce_fall_damage_with_roll(10.0, u32::MAX, 99), 3.0);

        // Reduction clamps at 0 HP and rejects non-positive / non-finite damage.
        assert_eq!(reduce_fall_damage_with_roll(7.0, 100, 0), 0.0);
        assert_eq!(reduce_fall_damage_with_roll(4.0, 100, 0), 0.0);
        assert_eq!(reduce_fall_damage_with_roll(0.0, 100, 0), 0.0);
        assert_eq!(reduce_fall_damage_with_roll(-2.0, 100, 0), 0.0);
        assert_eq!(reduce_fall_damage_with_roll(f32::NAN, 100, 0), 0.0);
        assert_eq!(reduce_fall_damage_with_roll(f32::INFINITY, 100, 0), 0.0);
    }

    #[test]
    fn only_attacks_can_be_dodged() {
        for damage_type in [
            DamageType::PlayerAttack,
            DamageType::MobAttack,
            DamageType::MobAttackNoAggro,
            DamageType::Arrow,
            DamageType::Trident,
            DamageType::MobProjectile,
            DamageType::MaceSmash,
            DamageType::WindCharge,
        ] {
            assert!(is_dodgeable(damage_type), "{damage_type:?}");
        }
        for damage_type in [
            DamageType::GenericKill,
            DamageType::OutOfWorld,
            DamageType::OutsideBorder,
            DamageType::Generic,
            DamageType::Drown,
            DamageType::Starve,
            DamageType::InWall,
            DamageType::Lava,
            DamageType::OnFire,
            DamageType::Fall,
            DamageType::Magic,
            DamageType::Wither,
        ] {
            assert!(!is_dodgeable(damage_type), "{damage_type:?}");
        }
    }

    #[test]
    fn dodges_linearly_up_to_20_percent_at_level_100() {
        // Level 0 never dodges.
        assert!(!should_dodge_with_roll(0, 0));

        // Level 1: 0.2% chance (roll == 0 out of 0..500).
        assert!(should_dodge_with_roll(1, 0));
        assert!(!should_dodge_with_roll(1, 1));

        // Level 50: 10% chance (0..50 out of 0..500).
        assert!(should_dodge_with_roll(50, 49));
        assert!(!should_dodge_with_roll(50, 50));

        // Level 100 and above: 20% chance (0..100 out of 0..500, capped at 100).
        assert!(should_dodge_with_roll(100, 99));
        assert!(!should_dodge_with_roll(100, 100));
        assert!(should_dodge_with_roll(u32::MAX, 99));
        assert!(!should_dodge_with_roll(u32::MAX, 100));
    }
}
