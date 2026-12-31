pub(crate) mod acrobatics;
pub(crate) mod alchemy;
mod announcement;
pub(crate) mod archery;
pub(crate) mod axes;
pub(crate) mod block_experience;
pub(crate) mod crossbows;
pub(crate) mod excavation;
mod experience;
pub(crate) mod forging;
pub(crate) mod herbalism;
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

use pumpkin_plugin_api::Player;
use pumpkin_plugin_api::common::Hand;

use self::skill_manager::SkillType;
use crate::vanilla_key;

const PVE_EXPERIENCE_MULTIPLIER: f32 = 0.5;

/// Player melee damage kinds that map to combat skills based on held weapons.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum MeleeAttackKind {
    Player,
    MaceSmash,
    Spear,
}

/// The combat skill trained by a player melee attack, based on the attack kind and held weapon.
pub(crate) async fn attack_skill(attacker: &Player, kind: MeleeAttackKind) -> Option<SkillType> {
    let main_key = match attacker.get_item_in_hand(Hand::Right) {
        Some(stack) => Some(stack.get_registry_key().await),
        None => None,
    };
    if kind == MeleeAttackKind::Spear {
        if main_key.as_deref().is_some_and(spears::is_spear) {
            return Some(SkillType::Spears);
        }
        let off_key = match attacker.get_item_in_hand(Hand::Left) {
            Some(stack) => Some(stack.get_registry_key().await),
            None => None,
        };
        return resolve_attack_skill(main_key.as_deref(), off_key.as_deref(), kind);
    }
    resolve_attack_skill(main_key.as_deref(), None, kind)
}

fn resolve_attack_skill(
    main_key: Option<&str>,
    off_key: Option<&str>,
    kind: MeleeAttackKind,
) -> Option<SkillType> {
    if kind == MeleeAttackKind::Spear {
        return (main_key.is_some_and(spears::is_spear) || off_key.is_some_and(spears::is_spear))
            .then_some(SkillType::Spears);
    }
    let Some(key) = main_key else {
        return (kind != MeleeAttackKind::MaceSmash).then_some(SkillType::Unarmed);
    };
    if kind == MeleeAttackKind::MaceSmash {
        return maces::is_mace(key).then_some(SkillType::Maces);
    }
    // Custom items yield `None` here and train nothing.
    match vanilla_key(key) {
        Some("air") => Some(SkillType::Unarmed),
        Some(id) if axes::is_axe(id) => Some(SkillType::Axes),
        Some(id) if swords::is_sword(id) => Some(SkillType::Swords),
        Some(id) if maces::is_mace(id) => Some(SkillType::Maces),
        Some(id) if spears::is_spear(id) => Some(SkillType::Spears),
        Some(id) if tridents::is_trident(id) => Some(SkillType::Tridents),
        _ => None,
    }
}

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

    #[test]
    fn resolves_trident_melee_attacks_from_main_hand_only() {
        assert_eq!(
            resolve_attack_skill(Some("minecraft:trident"), None, MeleeAttackKind::Player),
            Some(SkillType::Tridents)
        );
        assert_eq!(
            resolve_attack_skill(Some("trident"), None, MeleeAttackKind::Player),
            Some(SkillType::Tridents)
        );
        assert_eq!(
            resolve_attack_skill(Some("custom:trident"), None, MeleeAttackKind::Player),
            None
        );
        assert_eq!(
            resolve_attack_skill(None, Some("minecraft:trident"), MeleeAttackKind::Player),
            Some(SkillType::Unarmed)
        );
        assert_eq!(
            resolve_attack_skill(Some("minecraft:trident"), None, MeleeAttackKind::MaceSmash),
            None
        );
        assert_eq!(
            resolve_attack_skill(Some("minecraft:trident"), None, MeleeAttackKind::Spear),
            None
        );
    }

    #[test]
    fn resolves_spear_attacks_from_damage_cause_and_hands() {
        assert_eq!(
            resolve_attack_skill(
                Some("minecraft:diamond_spear"),
                None,
                MeleeAttackKind::Spear
            ),
            Some(SkillType::Spears)
        );
        assert_eq!(
            resolve_attack_skill(None, Some("minecraft:iron_spear"), MeleeAttackKind::Spear),
            Some(SkillType::Spears)
        );
        assert_eq!(
            resolve_attack_skill(
                Some("minecraft:diamond_sword"),
                Some("minecraft:wooden_spear"),
                MeleeAttackKind::Spear,
            ),
            Some(SkillType::Spears)
        );
        assert_eq!(
            resolve_attack_skill(
                Some("minecraft:copper_spear"),
                None,
                MeleeAttackKind::Player
            ),
            Some(SkillType::Spears)
        );
        assert_eq!(
            resolve_attack_skill(Some("custom:diamond_spear"), None, MeleeAttackKind::Spear),
            None
        );
        assert_eq!(
            resolve_attack_skill(None, None, MeleeAttackKind::Spear),
            None
        );
        assert_eq!(
            resolve_attack_skill(
                Some("minecraft:diamond_sword"),
                None,
                MeleeAttackKind::Spear
            ),
            None
        );
        assert_eq!(
            resolve_attack_skill(None, None, MeleeAttackKind::Player),
            Some(SkillType::Unarmed)
        );
    }
}
