pub(crate) mod acrobatics;
pub(crate) mod alchemy;
mod announcement;
pub(crate) mod archery;
pub(crate) mod axes;
pub(crate) mod block_experience;
pub(crate) mod block_owner_tracker;
pub(crate) mod combat;
pub(crate) mod crossbows;
pub(crate) mod excavation;
mod experience;
pub(crate) mod forging;
pub(crate) mod herbalism;
pub(crate) mod limit_break;
pub(crate) mod maces;
pub(crate) mod mining;
pub(crate) mod placed_block_tracker;
pub(crate) mod salvage;
pub mod skill_manager;
pub(crate) mod smelting;
pub(crate) mod spears;
pub(crate) mod swords;
pub(crate) mod taming;
pub(crate) mod tridents;
pub(crate) mod unarmed;

const PVE_EXPERIENCE_MULTIPLIER: f32 = 0.5;

/// Combat experience for one hit: full damage against players, half against other entities.
pub(crate) fn experience_for_damage(damage: f32, target_is_player: bool) -> u32 {
    if !damage.is_finite() || damage <= 0.0 {
        return 0;
    }
    let scaled = if target_is_player {
        damage
    } else {
        damage * PVE_EXPERIENCE_MULTIPLIER
    };
    scaled.floor() as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounds_damage_down_to_whole_experience_with_pve_scaling() {
        for (damage, pvp, pve) in [
            (0.9, 0, 0),
            (1.0, 1, 0),
            (1.9, 1, 0),
            (2.0, 2, 1),
            (5.9, 5, 2),
            (0.0, 0, 0),
            (-1.5, 0, 0),
            (f32::MAX, u32::MAX, u32::MAX),
        ] {
            assert_eq!(experience_for_damage(damage, true), pvp, "pvp {damage}");
            assert_eq!(experience_for_damage(damage, false), pve, "pve {damage}");
        }
        for target_is_player in [true, false] {
            assert_eq!(experience_for_damage(f32::NAN, target_is_player), 0);
            assert_eq!(experience_for_damage(f32::INFINITY, target_is_player), 0);
            assert_eq!(
                experience_for_damage(f32::NEG_INFINITY, target_is_player),
                0
            );
        }
    }
}
