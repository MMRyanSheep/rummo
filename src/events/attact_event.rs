use pumpkin_plugin_api::common::Hand;
use pumpkin_plugin_api::events::{
    EntityDamageByEntityEvent, EventHandler, EventPriority, EventRef,
};
use pumpkin_plugin_api::{Context, DamageType, EntityType, MobData, Player, Server};

use super::player_index;
use crate::abilities::unarmed::berserk;
use crate::skills::archery;
use crate::skills::archery::config::{ArcheryConfig, ArcheryExperienceConfig};
use crate::skills::axes::{armor, effects, is_axe};
use crate::skills::crossbows;
use crate::skills::crossbows::config::{CrossbowsConfig, CrossbowsExperienceConfig};
use crate::skills::experience_for_damage;
use crate::skills::maces::config::MacesConfig;
use crate::skills::maces::{self, is_mace};
use crate::skills::skill_manager::{SkillManager, SkillType, from_pumpkin_uuid};
use crate::skills::spears::config::SpearsConfig;
use crate::skills::spears::{self, is_spear};
use crate::skills::swords::config::{CounterConfig, SwordsConfig};
use crate::skills::swords::counter::{self, Counter};
use crate::skills::swords::{self, is_sword};
use crate::skills::taming;
use crate::skills::taming::config::{CombatExperienceConfig, TamingConfig};
use crate::skills::tridents::config::{TridentsConfig, TridentsExperienceConfig};
use crate::skills::tridents::{self, is_trident};
use crate::skills::unarmed;
use crate::vanilla_key;

pub(crate) struct CombatAttackConfig {
    pub(crate) swords: SwordsConfig,
    pub(crate) maces: MacesConfig,
    pub(crate) spears: SpearsConfig,
    pub(crate) taming: TamingConfig,
    pub(crate) archery: ArcheryConfig,
    pub(crate) crossbows: CrossbowsConfig,
    pub(crate) tridents: TridentsConfig,
}

pub(crate) fn register(context: &Context, config: CombatAttackConfig) {
    context.register_event_handler(config, EventPriority::Normal, true);
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum AttackCause {
    Player,
    MaceSmash,
    Spear,
    Mob,
    Arrow,
    Trident,
    Other,
}

impl AttackCause {
    fn parse(cause: &str) -> Self {
        if !cause.starts_with("DamageType {") {
            return Self::Other;
        }
        let Some(rest) = cause.split("message_id: \"").nth(1) else {
            return Self::Other;
        };
        let Some((id, _)) = rest.split_once("\",") else {
            return Self::Other;
        };
        match id {
            "player" => Self::Player,
            "mace_smash" => Self::MaceSmash,
            "spear" => Self::Spear,
            "mob" => Self::Mob,
            "arrow" => Self::Arrow,
            "trident" => Self::Trident,
            _ => Self::Other,
        }
    }

    fn is_player_attack(self) -> bool {
        matches!(self, Self::Player | Self::MaceSmash | Self::Spear)
    }

    fn is_melee_attack(self) -> bool {
        matches!(
            self,
            Self::Player | Self::MaceSmash | Self::Spear | Self::Mob
        )
    }
}

impl EventHandler<EntityDamageByEntityEvent> for CombatAttackConfig {
    async fn handle(&self, server: Server, event: EventRef<'_, EntityDamageByEntityEvent>) {
        let Ok(mut data) = event.get() else {
            return;
        };
        if data.cancelled || !data.damage.is_finite() || data.damage <= 0.0 {
            return;
        }
        let cause = AttackCause::parse(&data.cause);
        if cause == AttackCause::Other {
            return;
        }

        let defender = player_index::get_player_with_uuid(&server, data.entity_id);
        // A countered melee hit never lands, so it trains and triggers nothing for the attacker.
        if cause.is_melee_attack()
            && let Some((defender, defender_uuid)) = defender.as_ref()
            && data.damager_id != data.entity_id
            && let Some(counter) =
                roll_counter(&self.swords.counter, defender, *defender_uuid).await
        {
            let damager_id = data.damager_id;
            let damage = data.damage;
            data.cancelled = true;
            if let Err(error) = event.set(data) {
                tracing::error!(%error, "Failed to cancel countered attack");
            }
            if counter == Counter::Reflected {
                reflect_damage(defender, damager_id, damage).await;
            }
            return;
        }
        // Non-player-melee hits only matter for the counter above, pet combat Taming XP, and ranged weapon XP.
        if !cause.is_player_attack() {
            match cause {
                AttackCause::Mob => award_pet_taming_exp(
                    &server,
                    &data,
                    defender.as_ref(),
                    &self.taming.combat_experience,
                ),
                AttackCause::Arrow => award_ranged_arrow_exp(
                    &server,
                    &data,
                    defender.as_ref(),
                    &self.archery.experience,
                    &self.crossbows.experience,
                ),
                AttackCause::Trident => award_thrown_trident_exp(
                    &server,
                    &data,
                    defender.as_ref(),
                    &self.tridents.experience,
                ),
                AttackCause::Player
                | AttackCause::MaceSmash
                | AttackCause::Spear
                | AttackCause::Other => {}
            }
            return;
        }
        if data.damager_id == data.entity_id {
            return;
        }
        let Some((attacker, attacker_uuid)) =
            player_index::get_player_with_uuid(&server, data.damager_id)
        else {
            return;
        };

        let target_is_player = defender.is_some();
        let defender_player = defender.as_ref().map(|(player, _)| player);
        let target_living = if target_is_player {
            None
        } else {
            let Some(living) = data
                .target_world
                .get_entity_by_id(data.entity_id)
                .filter(|entity| entity.get_type() != EntityType::ArmorStand)
                .and_then(|entity| entity.as_living())
            else {
                return;
            };
            Some(living)
        };

        let Some(skill) = attack_skill(&attacker, cause).await else {
            return;
        };

        let experience = match skill {
            SkillType::Maces => maces::experience_for_damage(data.damage, target_is_player),
            SkillType::Spears => spears::experience_for_damage(data.damage, target_is_player),
            SkillType::Tridents => tridents::experience_for_damage(
                &self.tridents.experience,
                data.damage,
                target_is_player,
            ),
            _ => experience_for_damage(data.damage, target_is_player),
        };
        let updated_level = if experience > 0 {
            match SkillManager::add_exp_with_uuid(&attacker, attacker_uuid, skill, experience) {
                Ok(info) => Some(info.level),
                Err(error) => {
                    tracing::error!(attacker_id = data.damager_id, skill = skill.id(), %error, "Failed to add combat experience");
                    None
                }
            }
        } else {
            None
        };

        let skill_level = |skill_type: SkillType| -> Option<u32> {
            if let Some(level) = updated_level {
                return Some(level);
            }
            match SkillManager::get_level_by_uuid(attacker_uuid, skill_type) {
                Ok(level) => Some(level),
                Err(error) => {
                    tracing::error!(attacker_id = data.damager_id, skill = skill_type.id(), %error, "Failed to read combat skill level");
                    None
                }
            }
        };

        let original_damage = data.damage;
        match skill {
            SkillType::Axes => {
                if let Some(level) = skill_level(SkillType::Axes) {
                    data.damage = effects::multiply_damage(data.damage, target_is_player, level);
                    if let Some(target) = defender_player {
                        armor::wear_player_armor(target, level).await;
                    }
                }
            }
            SkillType::Unarmed => {
                if let Some(level) = skill_level(SkillType::Unarmed) {
                    data.damage = unarmed::effects::add_bonus_damage(data.damage, level);
                    if let Some(target) = defender_player {
                        unarmed::disarm::try_disarm(target, level).await;
                    }
                }
                data.damage = berserk::boost_damage_for_uuid(attacker_uuid, data.damage);
            }
            SkillType::Swords => {
                if let Some(level) = skill_level(SkillType::Swords) {
                    data.damage = swords::effects::add_bonus_damage(data.damage, level);
                    if let Some(target) = defender_player {
                        swords::rupture_manager::try_rupture(&self.swords.rupture, target, level);
                    }
                }
            }
            SkillType::Maces => {
                if let Some(level) = skill_level(SkillType::Maces) {
                    data.damage = maces::crush::add_bonus_damage(
                        &self.maces.crush,
                        data.damage,
                        level,
                        target_is_player,
                    );
                    if let Some(target) = defender_player {
                        maces::cripple::try_cripple_player(
                            &self.maces.cripple,
                            target,
                            level,
                            maces::cripple::FULL_ATTACK_STRENGTH,
                        )
                        .await;
                    } else if let Some(target) = target_living.as_ref() {
                        maces::cripple::try_cripple_living(
                            &self.maces.cripple,
                            target,
                            level,
                            maces::cripple::FULL_ATTACK_STRENGTH,
                        )
                        .await;
                    }
                }
            }
            SkillType::Spears => {
                if let Some(level) = skill_level(SkillType::Spears) {
                    data.damage = spears::mastery::add_bonus_damage(
                        &self.spears.spear_mastery,
                        data.damage,
                        level,
                        target_is_player,
                        spears::FULL_ATTACK_STRENGTH,
                    );
                    spears::momentum::try_apply_momentum(
                        &self.spears.momentum,
                        &attacker,
                        level,
                        spears::FULL_ATTACK_STRENGTH,
                    )
                    .await;
                }
            }
            SkillType::Mining
            | SkillType::Forging
            | SkillType::Acrobatics
            | SkillType::Woodcutting
            | SkillType::Herbalism
            | SkillType::Alchemy
            | SkillType::Excavation
            | SkillType::Taming
            | SkillType::Archery
            | SkillType::Crossbows
            | SkillType::Tridents => {}
        }

        if data.damage != original_damage
            && let Err(error) = event.set(data)
        {
            tracing::error!(%error, "Failed to apply combat damage changes");
        }
    }
}

/// Awards Taming experience to a tamed wolf's online owner when the wolf damages a valid target.
fn award_pet_taming_exp(
    server: &Server,
    data: &EntityDamageByEntityEvent,
    defender: Option<&(Player, u128)>,
    config: &CombatExperienceConfig,
) {
    if data.damager_id == data.entity_id {
        return;
    }
    let Some(damager) = data.target_world.get_entity_by_id(data.damager_id) else {
        return;
    };
    if damager.get_type() != EntityType::Wolf {
        return;
    }
    let Some(mob) = damager.as_mob() else {
        return;
    };
    let MobData::Wolf(wolf_data) = mob.get_mob_data() else {
        return;
    };
    let Some(owner_pumpkin_uuid) = taming::tamed_wolf_owner(&wolf_data) else {
        return;
    };
    let owner_uuid = from_pumpkin_uuid(owner_pumpkin_uuid);
    if defender.is_some_and(|(_, defender_uuid)| *defender_uuid == owner_uuid) {
        return;
    }
    let Some(owner) = server.get_player_by_uuid(owner_pumpkin_uuid) else {
        return;
    };

    let target_is_player = defender.is_some();
    let valid_living_target = target_is_player
        || data
            .target_world
            .get_entity_by_id(data.entity_id)
            .is_some_and(|entity| {
                entity.get_type() != EntityType::ArmorStand && entity.is_living()
            });
    if !valid_living_target {
        return;
    }

    let experience = taming::experience_for_pet_damage(config, data.damage, target_is_player);
    if experience == 0 {
        return;
    }
    if let Err(error) =
        SkillManager::add_exp_with_uuid(&owner, owner_uuid, SkillType::Taming, experience)
    {
        tracing::error!(
            pet_id = data.damager_id,
            %error,
            "Failed to add pet combat taming experience"
        );
    }
}

/// Resolves the online player shooter/thrower for a ranged projectile hit, rejecting self-hits.
fn resolve_ranged_shooter(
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

/// Awards Crossbows or Archery experience to an arrow's online shooter when it damages a valid target.
fn award_ranged_arrow_exp(
    server: &Server,
    data: &EntityDamageByEntityEvent,
    defender: Option<&(Player, u128)>,
    archery_config: &ArcheryExperienceConfig,
    crossbows_config: &CrossbowsExperienceConfig,
) {
    let Some((shooter, shooter_uuid)) = resolve_ranged_shooter(server, data, defender) else {
        return;
    };

    let target_is_player = defender.is_some();
    let target_entity = if target_is_player {
        None
    } else {
        let Some(entity) = data
            .target_world
            .get_entity_by_id(data.entity_id)
            .filter(|entity| entity.get_type() != EntityType::ArmorStand && entity.is_living())
        else {
            return;
        };
        Some(entity)
    };

    // FIXME(pumpkin-upstream): Upstream Pumpkin's player `CrossbowItem` does not fire
    // `EntityShootBowEvent` yet, so Crossbows XP will not take effect in-game until upstream wires it.
    if let Some(shot) = crossbows::shot_tracker::shot_for_projectile(data.damager_id, shooter_uuid)
    {
        if from_pumpkin_uuid(data.target_world.get_uuid()) != shot.world_uuid {
            return;
        }
        let target_pos = if let Some((defender_player, _)) = defender {
            defender_player.get_position()
        } else if let Some(entity) = target_entity.as_ref() {
            entity.get_position()
        } else {
            return;
        };
        let Some(distance) = crossbows::distance_3d(shot.launch_pos, target_pos) else {
            return;
        };
        let experience = crossbows::experience_for_arrow_damage(
            crossbows_config,
            data.damage,
            distance,
            target_is_player,
        );
        if experience == 0 {
            return;
        }
        if let Err(error) = SkillManager::add_exp_with_uuid(
            &shooter,
            shooter_uuid,
            SkillType::Crossbows,
            experience,
        ) {
            tracing::error!(
                damager_id = data.damager_id,
                %error,
                "Failed to add crossbows experience"
            );
        }
        return;
    }

    // FIXME(pumpkin-upstream): Upstream Pumpkin's player `BowItem` does not fire
    // `EntityShootBowEvent` yet, so Archery XP will not take effect in-game until upstream wires it.
    let Some(force) = archery::shot_tracker::force_for_uuid(shooter_uuid) else {
        return;
    };
    let experience =
        archery::experience_for_arrow_damage(archery_config, data.damage, force, target_is_player);
    if experience == 0 {
        return;
    }
    if let Err(error) =
        SkillManager::add_exp_with_uuid(&shooter, shooter_uuid, SkillType::Archery, experience)
    {
        tracing::error!(
            damager_id = data.damager_id,
            %error,
            "Failed to add archery experience"
        );
    }
}

/// Awards Tridents experience to a thrown trident's online owner when it damages a valid target.
fn award_thrown_trident_exp(
    server: &Server,
    data: &EntityDamageByEntityEvent,
    defender: Option<&(Player, u128)>,
    config: &TridentsExperienceConfig,
) {
    let Some((thrower, thrower_uuid)) = resolve_ranged_shooter(server, data, defender) else {
        return;
    };

    let target_is_player = defender.is_some();
    let valid_living_target = target_is_player
        || data
            .target_world
            .get_entity_by_id(data.entity_id)
            .is_some_and(|entity| {
                entity.get_type() != EntityType::ArmorStand && entity.is_living()
            });
    if !valid_living_target {
        return;
    }

    let experience = tridents::experience_for_damage(config, data.damage, target_is_player);
    if experience == 0 {
        return;
    }
    if let Err(error) =
        SkillManager::add_exp_with_uuid(&thrower, thrower_uuid, SkillType::Tridents, experience)
    {
        tracing::error!(
            damager_id = data.damager_id,
            %error,
            "Failed to add tridents experience"
        );
    }
}

/// The combat skill trained by the attack, based on the damage cause and held weapon.
async fn attack_skill(attacker: &Player, cause: AttackCause) -> Option<SkillType> {
    let main_key = match attacker.get_item_in_hand(Hand::Right) {
        Some(stack) => Some(stack.get_registry_key().await),
        None => None,
    };
    if cause == AttackCause::Spear {
        if main_key.as_deref().is_some_and(is_spear) {
            return Some(SkillType::Spears);
        }
        let off_key = match attacker.get_item_in_hand(Hand::Left) {
            Some(stack) => Some(stack.get_registry_key().await),
            None => None,
        };
        return resolve_attack_skill_parsed(main_key.as_deref(), off_key.as_deref(), cause);
    }
    resolve_attack_skill_parsed(main_key.as_deref(), None, cause)
}

#[cfg(test)]
fn resolve_attack_skill(
    main_key: Option<&str>,
    off_key: Option<&str>,
    cause: &str,
) -> Option<SkillType> {
    resolve_attack_skill_parsed(main_key, off_key, AttackCause::parse(cause))
}

fn resolve_attack_skill_parsed(
    main_key: Option<&str>,
    off_key: Option<&str>,
    cause: AttackCause,
) -> Option<SkillType> {
    if cause == AttackCause::Spear {
        return (main_key.is_some_and(is_spear) || off_key.is_some_and(is_spear))
            .then_some(SkillType::Spears);
    }
    let Some(key) = main_key else {
        return (cause != AttackCause::MaceSmash).then_some(SkillType::Unarmed);
    };
    if cause == AttackCause::MaceSmash {
        return is_mace(key).then_some(SkillType::Maces);
    }
    // Custom items yield `None` here and train nothing.
    match vanilla_key(key) {
        Some("air") => Some(SkillType::Unarmed),
        Some(id) if is_axe(id) => Some(SkillType::Axes),
        Some(id) if is_sword(id) => Some(SkillType::Swords),
        Some(id) if is_mace(id) => Some(SkillType::Maces),
        Some(id) if is_spear(id) => Some(SkillType::Spears),
        Some(id) if is_trident(id) => Some(SkillType::Tridents),
        _ => None,
    }
}

/// Rolls the defender's counter attack, checking cached level and RNG before touching the host item stack.
async fn roll_counter(
    config: &CounterConfig,
    defender: &Player,
    defender_uuid: u128,
) -> Option<Counter> {
    let level = match SkillManager::get_level_by_uuid(defender_uuid, SkillType::Swords) {
        Ok(level) => level,
        Err(error) => {
            tracing::error!(defender_id = defender.as_entity().get_id(), %error, "Failed to read swords level for counter");
            return None;
        }
    };
    let counter = counter::roll(config, level)?;
    let stack = defender.get_item_in_hand(Hand::Right)?;
    is_sword(&stack.get_registry_key().await).then_some(counter)
}

/// Deals a countered hit back to the living entity that made it.
async fn reflect_damage(defender: &Player, attacker_id: i32, damage: f32) {
    if let Some(attacker) = defender
        .get_world()
        .get_entity_by_id(attacker_id)
        .and_then(|entity| entity.as_living())
    {
        // Damage dealt by a plugin has no attacker, so it cannot be countered again.
        attacker.damage(damage, DamageType::Thorns).await;
    }
}

#[cfg(test)]
fn is_player_attack(cause: &str) -> bool {
    AttackCause::parse(cause) == AttackCause::Player
}

#[cfg(test)]
fn is_mace_smash(cause: &str) -> bool {
    AttackCause::parse(cause) == AttackCause::MaceSmash
}

#[cfg(test)]
fn is_spear_attack(cause: &str) -> bool {
    AttackCause::parse(cause) == AttackCause::Spear
}

#[cfg(test)]
fn is_mob_attack(cause: &str) -> bool {
    AttackCause::parse(cause) == AttackCause::Mob
}

#[cfg(test)]
fn is_arrow_attack(cause: &str) -> bool {
    AttackCause::parse(cause) == AttackCause::Arrow
}

#[cfg(test)]
fn is_trident_attack(cause: &str) -> bool {
    AttackCause::parse(cause) == AttackCause::Trident
}

#[cfg(test)]
mod tests {
    use super::{
        AttackCause, SkillType, is_arrow_attack, is_mace_smash, is_mob_attack, is_player_attack,
        is_spear_attack, is_trident_attack, resolve_attack_skill,
    };

    const PLAYER_CAUSE: &str = r#"DamageType { death_message_type: Default, exhaustion: 0.1, effects: None, message_id: "player", scaling: WhenCausedByLivingNonPlayer, id: 34 }"#;
    const MACE_SMASH_CAUSE: &str = r#"DamageType { death_message_type: Default, exhaustion: 0.1, effects: None, message_id: "mace_smash", scaling: WhenCausedByLivingNonPlayer, id: 26 }"#;
    const SPEAR_CAUSE: &str = r#"DamageType { death_message_type: Default, exhaustion: 0.1, effects: None, message_id: "spear", scaling: WhenCausedByLivingNonPlayer, id: 37 }"#;
    const ARROW_CAUSE: &str = r#"DamageType { death_message_type: Default, exhaustion: 0.1, effects: None, message_id: "arrow", scaling: WhenCausedByLivingNonPlayer, id: 0 }"#;
    const TRIDENT_CAUSE: &str = r#"DamageType { death_message_type: Default, exhaustion: 0.1, effects: None, message_id: "trident", scaling: WhenCausedByLivingNonPlayer, id: 46 }"#;

    #[test]
    fn recognizes_player_melee_mace_smash_and_spear_damage_in_the_host_event() {
        assert!(is_player_attack(PLAYER_CAUSE));
        assert!(!is_mace_smash(PLAYER_CAUSE));
        assert!(!is_spear_attack(PLAYER_CAUSE));
        assert!(!is_mob_attack(PLAYER_CAUSE));
        assert!(!is_arrow_attack(PLAYER_CAUSE));
        assert!(!is_trident_attack(PLAYER_CAUSE));

        assert!(is_mace_smash(MACE_SMASH_CAUSE));
        assert!(!is_player_attack(MACE_SMASH_CAUSE));
        assert!(!is_spear_attack(MACE_SMASH_CAUSE));
        assert!(!is_mob_attack(MACE_SMASH_CAUSE));
        assert!(!is_arrow_attack(MACE_SMASH_CAUSE));
        assert!(!is_trident_attack(MACE_SMASH_CAUSE));

        assert!(is_spear_attack(SPEAR_CAUSE));
        assert!(!is_player_attack(SPEAR_CAUSE));
        assert!(!is_mace_smash(SPEAR_CAUSE));
        assert!(!is_mob_attack(SPEAR_CAUSE));
        assert!(!is_arrow_attack(SPEAR_CAUSE));
        assert!(!is_trident_attack(SPEAR_CAUSE));

        assert!(is_arrow_attack(ARROW_CAUSE));
        assert!(!is_trident_attack(ARROW_CAUSE));
        assert!(!AttackCause::parse(ARROW_CAUSE).is_melee_attack());
        assert!(!AttackCause::parse(ARROW_CAUSE).is_player_attack());

        assert!(is_trident_attack(TRIDENT_CAUSE));
        assert!(!is_arrow_attack(TRIDENT_CAUSE));
        assert!(!AttackCause::parse(TRIDENT_CAUSE).is_melee_attack());
        assert!(!AttackCause::parse(TRIDENT_CAUSE).is_player_attack());

        assert!(is_mob_attack(
            &PLAYER_CAUSE.replace("\"player\"", "\"mob\"")
        ));
        assert!(
            AttackCause::parse(&PLAYER_CAUSE.replace("\"player\"", "\"mob\"")).is_melee_attack()
        );
        for message_id in ["mob", "arrow", "trident", "explosion.player", "thorns"] {
            let cause = PLAYER_CAUSE.replace("\"player\"", &format!("\"{message_id}\""));
            assert!(!is_player_attack(&cause));
            assert!(!is_mace_smash(&cause));
            assert!(!is_spear_attack(&cause));
        }
    }

    #[test]
    fn resolves_trident_melee_attacks_from_main_hand_only() {
        assert_eq!(
            resolve_attack_skill(Some("minecraft:trident"), None, PLAYER_CAUSE),
            Some(SkillType::Tridents)
        );
        assert_eq!(
            resolve_attack_skill(Some("trident"), None, PLAYER_CAUSE),
            Some(SkillType::Tridents)
        );
        assert_eq!(
            resolve_attack_skill(Some("custom:trident"), None, PLAYER_CAUSE),
            None
        );
        assert_eq!(
            resolve_attack_skill(None, Some("minecraft:trident"), PLAYER_CAUSE),
            Some(SkillType::Unarmed)
        );
        assert_eq!(
            resolve_attack_skill(Some("minecraft:trident"), None, MACE_SMASH_CAUSE),
            None
        );
        assert_eq!(
            resolve_attack_skill(Some("minecraft:trident"), None, SPEAR_CAUSE),
            None
        );
    }

    #[test]
    fn resolves_spear_attacks_from_damage_cause_and_hands() {
        assert_eq!(
            resolve_attack_skill(Some("minecraft:diamond_spear"), None, SPEAR_CAUSE),
            Some(SkillType::Spears)
        );
        assert_eq!(
            resolve_attack_skill(None, Some("minecraft:iron_spear"), SPEAR_CAUSE),
            Some(SkillType::Spears)
        );
        assert_eq!(
            resolve_attack_skill(
                Some("minecraft:diamond_sword"),
                Some("minecraft:wooden_spear"),
                SPEAR_CAUSE,
            ),
            Some(SkillType::Spears)
        );
        assert_eq!(
            resolve_attack_skill(Some("minecraft:copper_spear"), None, PLAYER_CAUSE),
            Some(SkillType::Spears)
        );
        assert_eq!(
            resolve_attack_skill(Some("custom:diamond_spear"), None, SPEAR_CAUSE),
            None
        );
        assert_eq!(resolve_attack_skill(None, None, SPEAR_CAUSE), None);
        assert_eq!(
            resolve_attack_skill(Some("minecraft:diamond_sword"), None, SPEAR_CAUSE),
            None
        );
        assert_eq!(
            resolve_attack_skill(None, None, PLAYER_CAUSE),
            Some(SkillType::Unarmed)
        );
    }
}
