pub(crate) mod config;

use pumpkin_plugin_api::WolfData;
use pumpkin_plugin_api::uuid::Uuid;

use self::config::CombatExperienceConfig;

const PVE_EXPERIENCE_MULTIPLIER: f64 = 0.5;

/// Resolves the owner UUID of a tamed wolf from its `WolfData`.
pub(crate) const fn tamed_wolf_owner(wolf: &WolfData) -> Option<Uuid> {
    if !wolf.is_tamed {
        return None;
    }
    wolf.owner
}

/// Taming experience awarded to a pet's owner for one pet combat hit.
pub(crate) fn experience_for_pet_damage(
    config: &CombatExperienceConfig,
    damage: f32,
    target_is_player: bool,
) -> u32 {
    if !damage.is_finite()
        || damage <= 0.0
        || !config.multiplier.is_finite()
        || config.multiplier <= 0.0
        || !config.max_damage.is_finite()
        || config.max_damage <= 0.0
    {
        return 0;
    }
    let capped = f64::from(damage.min(config.max_damage));
    let pve_scale = if target_is_player {
        1.0
    } else {
        PVE_EXPERIENCE_MULTIPLIER
    };
    let scaled = capped * f64::from(config.multiplier) * pve_scale;
    if !scaled.is_finite() || scaled <= 0.0 {
        return 0;
    }
    scaled.floor().min(f64::from(u32::MAX)) as u32
}

#[cfg(test)]
mod tests {
    use pumpkin_plugin_api::DyeColor;

    use super::*;

    fn wolf_data(is_tamed: bool, owner: Option<Uuid>) -> WolfData {
        WolfData {
            is_tamed,
            owner,
            is_sitting: false,
            collar_color: DyeColor::Red,
            is_angry: false,
            is_begging: false,
        }
    }

    #[test]
    fn resolves_owner_only_for_tamed_wolves_with_owner() {
        use crate::skills::skill_manager::from_pumpkin_uuid;

        let owner = Uuid { high: 1, low: 2 };
        let expected = from_pumpkin_uuid(owner);
        assert_eq!(
            tamed_wolf_owner(&wolf_data(true, Some(owner))).map(from_pumpkin_uuid),
            Some(expected)
        );
        assert_eq!(
            tamed_wolf_owner(&wolf_data(false, Some(owner))).map(from_pumpkin_uuid),
            None
        );
        assert_eq!(
            tamed_wolf_owner(&wolf_data(true, None)).map(from_pumpkin_uuid),
            None
        );
        assert_eq!(
            tamed_wolf_owner(&wolf_data(false, None)).map(from_pumpkin_uuid),
            None
        );
    }

    #[test]
    fn calculates_pet_combat_experience_with_cap_and_scaling() {
        let default = CombatExperienceConfig::default();
        for (damage, pvp, pve) in [
            (0.9, 0, 0),
            (1.0, 1, 0),
            (2.0, 2, 1),
            (4.0, 4, 2),
            (5.9, 5, 2),
            (99.9, 99, 49),
            (100.0, 100, 50),
            (250.0, 100, 50),
            (f32::MAX, 100, 50),
            (0.0, 0, 0),
            (-1.5, 0, 0),
        ] {
            assert_eq!(
                experience_for_pet_damage(&default, damage, true),
                pvp,
                "pvp {damage}"
            );
            assert_eq!(
                experience_for_pet_damage(&default, damage, false),
                pve,
                "pve {damage}"
            );
        }

        for target_is_player in [true, false] {
            assert_eq!(
                experience_for_pet_damage(&default, f32::NAN, target_is_player),
                0
            );
            assert_eq!(
                experience_for_pet_damage(&default, f32::INFINITY, target_is_player),
                0
            );
            assert_eq!(
                experience_for_pet_damage(&default, f32::NEG_INFINITY, target_is_player),
                0
            );
        }

        let boosted = CombatExperienceConfig {
            multiplier: 2.5,
            max_damage: 20.0,
        };
        assert_eq!(experience_for_pet_damage(&boosted, 4.0, true), 10);
        assert_eq!(experience_for_pet_damage(&boosted, 4.0, false), 5);
        assert_eq!(experience_for_pet_damage(&boosted, 50.0, true), 50);
        assert_eq!(experience_for_pet_damage(&boosted, 50.0, false), 25);

        let disabled = CombatExperienceConfig {
            multiplier: 0.0,
            max_damage: 100.0,
        };
        assert_eq!(experience_for_pet_damage(&disabled, 10.0, true), 0);
        assert_eq!(experience_for_pet_damage(&disabled, 10.0, false), 0);
    }
}
