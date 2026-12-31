//! Shared combat types, target/shooter/weapon resolution, and combat experience helpers.

use pumpkin_plugin_api::common::Hand;
use pumpkin_plugin_api::events::EntityDamageByEntityEvent;
use pumpkin_plugin_api::{Entity, EntityType, Player, Server, World};

use super::archery::config::ArcheryConfig;
use super::axes;
use super::crossbows::config::CrossbowsConfig;
use super::maces::{self, config::MacesConfig};
use super::skill_manager::{SkillManager, SkillType, from_pumpkin_uuid};
use super::spears::{self, config::SpearsConfig};
use super::swords::{self, config::SwordsConfig};
use super::taming::config::TamingConfig;
use super::tridents::{self, config::TridentsConfig};
use crate::events::player_index;
use crate::vanilla_key;

/// Aggregated configuration for all combat-related skills.
pub(crate) struct CombatConfig {
    pub(crate) swords: SwordsConfig,
    pub(crate) maces: MacesConfig,
    pub(crate) spears: SpearsConfig,
    pub(crate) taming: TamingConfig,
    pub(crate) archery: ArcheryConfig,
    pub(crate) crossbows: CrossbowsConfig,
    pub(crate) tridents: TridentsConfig,
}

/// Player melee damage kinds that map to combat skills based on held weapons.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum MeleeAttackKind {
    Player,
    MaceSmash,
    Spear,
}

/// Valid combat target: either an online player or a living non-ArmorStand entity.
pub(crate) enum CombatTarget<'a> {
    Player { player: &'a Player, uuid: u128 },
    Living(Entity),
}

impl<'a> CombatTarget<'a> {
    pub(crate) fn as_player(&self) -> Option<&'a Player> {
        match self {
            Self::Player { player, .. } => Some(player),
            Self::Living(_) => None,
        }
    }

    pub(crate) fn position(&self) -> (f64, f64, f64) {
        match self {
            Self::Player { player, .. } => player.get_position(),
            Self::Living(entity) => entity.get_position(),
        }
    }

    pub(crate) fn is_player(&self) -> bool {
        matches!(self, Self::Player { .. })
    }
}

/// Resolves a valid combat target: either the online `defender` player or a living non-ArmorStand
/// entity in `world`.
pub(crate) fn resolve_target<'a>(
    world: &World,
    entity_id: i32,
    defender: Option<&'a (Player, u128)>,
) -> Option<CombatTarget<'a>> {
    if let Some((player, uuid)) = defender {
        return Some(CombatTarget::Player {
            player,
            uuid: *uuid,
        });
    }
    let entity = world
        .get_entity_by_id(entity_id)
        .filter(|entity| entity.get_type() != EntityType::ArmorStand && entity.is_living())?;
    Some(CombatTarget::Living(entity))
}

/// Resolves the online player shooter/thrower for a ranged projectile hit, rejecting self-hits.
pub(crate) fn resolve_ranged_shooter(
    server: &Server,
    data: &EntityDamageByEntityEvent,
    defender: Option<&(Player, u128)>,
) -> Option<(Player, u128)> {
    let (shooter, shooter_uuid) = if let Some(pumpkin_uuid) = data.shooter_uuid {
        let uuid = from_pumpkin_uuid(pumpkin_uuid);
        let player = server.get_player_by_uuid(pumpkin_uuid)?;
        (player, uuid)
    } else {
        player_index::get_player_with_uuid(server, data.damager_id)?
    };
    if defender.is_some_and(|(_, defender_uuid)| *defender_uuid == shooter_uuid)
        || shooter.as_entity().get_id() as i32 == data.entity_id
    {
        return None;
    }
    Some((shooter, shooter_uuid))
}

/// Context for a single player melee hit passed into a combat skill handler.
pub(crate) struct MeleeHit<'a> {
    pub(crate) attacker: &'a Player,
    pub(crate) attacker_uuid: u128,
    pub(crate) attacker_entity_id: i32,
    pub(crate) target: CombatTarget<'a>,
    pub(crate) damage: f32,
}

/// Context for a single player ranged projectile hit passed into a combat skill handler.
pub(crate) struct RangedHit<'a> {
    pub(crate) shooter: &'a Player,
    pub(crate) shooter_uuid: u128,
    pub(crate) projectile_id: i32,
    pub(crate) target: CombatTarget<'a>,
    pub(crate) target_world: &'a World,
    pub(crate) damage: f32,
}

/// Awards combat experience for `skill` (when positive) and returns the attacker's current level.
pub(crate) fn award_exp_and_level(
    hit: &MeleeHit<'_>,
    skill: SkillType,
    experience: u32,
) -> Option<u32> {
    if experience > 0 {
        match SkillManager::add_exp_with_uuid(hit.attacker, hit.attacker_uuid, skill, experience) {
            Ok(info) => return Some(info.level),
            Err(error) => {
                tracing::error!(
                    attacker_id = hit.attacker_entity_id,
                    skill = skill.id(),
                    %error,
                    "Failed to add combat experience"
                );
            }
        }
    }
    match SkillManager::get_level_by_uuid(hit.attacker_uuid, skill) {
        Ok(level) => Some(level),
        Err(error) => {
            tracing::error!(
                attacker_id = hit.attacker_entity_id,
                skill = skill.id(),
                %error,
                "Failed to read combat skill level"
            );
            None
        }
    }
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

#[cfg(test)]
mod tests {
    use super::*;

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
