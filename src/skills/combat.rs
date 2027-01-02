//! Shared combat types, target/shooter/weapon resolution, and combat experience helpers.

use std::path::Path;

use pumpkin_plugin_api::common::Hand;
use pumpkin_plugin_api::events::EntityDamageByEntityEvent;
use pumpkin_plugin_api::{Entity, EntityType, Player, Result, Server, World};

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
use crate::keys::RegistryKey;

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

impl CombatConfig {
    /// Loads every combat skill config from the plugin data directory.
    pub(crate) fn load(directory: &Path) -> Result<Self> {
        Ok(Self {
            swords: SwordsConfig::load(&directory.join("swords.toml"))?,
            maces: MacesConfig::load(&directory.join("maces.toml"))?,
            spears: SpearsConfig::load(&directory.join("spears.toml"))?,
            taming: TamingConfig::load(&directory.join("taming.toml"))?,
            archery: ArcheryConfig::load(&directory.join("archery.toml"))?,
            crossbows: CrossbowsConfig::load(&directory.join("crossbows.toml"))?,
            tridents: TridentsConfig::load(&directory.join("tridents.toml"))?,
        })
    }
}

/// Parsed damage source category for `EntityDamageByEntityEvent`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum AttackCause {
    Player,
    MaceSmash,
    Spear,
    Mob,
    Arrow,
    Trident,
    Other,
}

impl AttackCause {
    pub(crate) fn is_melee_attack(self) -> bool {
        matches!(
            self,
            Self::Player | Self::MaceSmash | Self::Spear | Self::Mob
        )
    }

    pub(crate) fn melee_kind(self) -> Option<MeleeAttackKind> {
        match self {
            Self::Player => Some(MeleeAttackKind::Player),
            Self::MaceSmash => Some(MeleeAttackKind::MaceSmash),
            Self::Spear => Some(MeleeAttackKind::Spear),
            Self::Mob | Self::Arrow | Self::Trident | Self::Other => None,
        }
    }
}

/// Player melee damage kinds that map to combat skills based on held weapons.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum MeleeAttackKind {
    Player,
    MaceSmash,
    Spear,
}

/// Combat skills that can be triggered by a player melee hit.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum MeleeSkill {
    Axes,
    Unarmed,
    Swords,
    Maces,
    Spears,
    Tridents,
}

enum DefenderState {
    NonPlayer,
    Unresolved(u128),
    Resolved(Option<(Player, u128)>),
}

/// Lazily resolved defender player for an `EntityDamageByEntityEvent`.
///
/// Checking `is_player()` and `uuid()` only reads the local `player_index` (zero cross-WASM calls).
/// Calling `resolve()` fetches the host `Player` handle at most once and caches the result.
pub(crate) struct Defender {
    entity_id: i32,
    state: DefenderState,
}

impl Defender {
    pub(crate) fn lookup(entity_id: i32) -> Self {
        let state = match player_index::uuid_for_entity_id(entity_id) {
            Some(uuid) => DefenderState::Unresolved(uuid),
            None => DefenderState::NonPlayer,
        };
        Self { entity_id, state }
    }

    pub(crate) const fn entity_id(&self) -> i32 {
        self.entity_id
    }

    pub(crate) fn is_player(&self) -> bool {
        self.uuid().is_some()
    }

    pub(crate) fn uuid(&self) -> Option<u128> {
        match &self.state {
            DefenderState::NonPlayer => None,
            DefenderState::Unresolved(uuid) => Some(*uuid),
            DefenderState::Resolved(player) => player.as_ref().map(|(_, uuid)| *uuid),
        }
    }

    pub(crate) fn resolve(&mut self, server: &Server) -> Option<&(Player, u128)> {
        if matches!(self.state, DefenderState::Unresolved(_)) {
            self.state =
                DefenderState::Resolved(player_index::get_player_with_uuid(server, self.entity_id));
        }
        match &self.state {
            DefenderState::Resolved(player) => player.as_ref(),
            DefenderState::NonPlayer | DefenderState::Unresolved(_) => None,
        }
    }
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
    server: &Server,
    world: &World,
    defender: &'a mut Defender,
) -> Option<CombatTarget<'a>> {
    let entity_id = defender.entity_id();
    if let Some((player, uuid)) = defender.resolve(server) {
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

/// Resolves the online player shooter/thrower for a ranged projectile hit, rejecting self-hits
/// and skipping host lookups for non-player or offline shooters.
pub(crate) fn resolve_ranged_shooter(
    server: &Server,
    data: &EntityDamageByEntityEvent,
    defender_uuid: Option<u128>,
) -> Option<(Player, u128)> {
    let (shooter, shooter_uuid, shooter_entity_id) = if let Some(pumpkin_uuid) = data.shooter_uuid {
        let uuid = from_pumpkin_uuid(pumpkin_uuid);
        if defender_uuid == Some(uuid) {
            return None;
        }
        let (player, entity_id) = player_index::get_player_by_uuid(server, uuid)?;
        (player, uuid, entity_id)
    } else {
        let (player, uuid) = player_index::get_player_with_uuid(server, data.damager_id)?;
        (player, uuid, data.damager_id)
    };
    if defender_uuid == Some(shooter_uuid) || shooter_entity_id == data.entity_id {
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
pub(crate) async fn attack_skill(attacker: &Player, kind: MeleeAttackKind) -> Option<MeleeSkill> {
    let main_key = match attacker.get_item_in_hand(Hand::Right) {
        Some(stack) => Some(stack.get_registry_key().await),
        None => None,
    };
    if kind == MeleeAttackKind::Spear {
        if main_key.as_deref().is_some_and(spears::is_spear) {
            return Some(MeleeSkill::Spears);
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
) -> Option<MeleeSkill> {
    if kind == MeleeAttackKind::Spear {
        return (main_key.is_some_and(spears::is_spear) || off_key.is_some_and(spears::is_spear))
            .then_some(MeleeSkill::Spears);
    }
    let Some(key) = main_key else {
        return (kind != MeleeAttackKind::MaceSmash).then_some(MeleeSkill::Unarmed);
    };
    if kind == MeleeAttackKind::MaceSmash {
        return maces::is_mace(key).then_some(MeleeSkill::Maces);
    }
    // Custom items yield `None` here and train nothing.
    let key = RegistryKey::new(key);
    if key.is_air() {
        Some(MeleeSkill::Unarmed)
    } else if axes::is_axe(key) {
        Some(MeleeSkill::Axes)
    } else if swords::is_sword(key) {
        Some(MeleeSkill::Swords)
    } else if maces::is_mace(key) {
        Some(MeleeSkill::Maces)
    } else if spears::is_spear(key) {
        Some(MeleeSkill::Spears)
    } else if tridents::is_trident(key) {
        Some(MeleeSkill::Tridents)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_trident_melee_attacks_from_main_hand_only() {
        assert_eq!(
            resolve_attack_skill(Some("minecraft:trident"), None, MeleeAttackKind::Player),
            Some(MeleeSkill::Tridents)
        );
        assert_eq!(
            resolve_attack_skill(Some("trident"), None, MeleeAttackKind::Player),
            Some(MeleeSkill::Tridents)
        );
        assert_eq!(
            resolve_attack_skill(Some("custom:trident"), None, MeleeAttackKind::Player),
            None
        );
        assert_eq!(
            resolve_attack_skill(None, Some("minecraft:trident"), MeleeAttackKind::Player),
            Some(MeleeSkill::Unarmed)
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
            Some(MeleeSkill::Spears)
        );
        assert_eq!(
            resolve_attack_skill(None, Some("minecraft:iron_spear"), MeleeAttackKind::Spear),
            Some(MeleeSkill::Spears)
        );
        assert_eq!(
            resolve_attack_skill(
                Some("minecraft:diamond_sword"),
                Some("minecraft:wooden_spear"),
                MeleeAttackKind::Spear,
            ),
            Some(MeleeSkill::Spears)
        );
        assert_eq!(
            resolve_attack_skill(
                Some("minecraft:copper_spear"),
                None,
                MeleeAttackKind::Player
            ),
            Some(MeleeSkill::Spears)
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
            Some(MeleeSkill::Unarmed)
        );
    }
}
