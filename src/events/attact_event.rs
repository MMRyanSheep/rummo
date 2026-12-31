use pumpkin_plugin_api::events::{
    EntityDamageByEntityEvent, EventHandler, EventPriority, EventRef,
};
use pumpkin_plugin_api::{Context, EntityType, Player, Server};

use super::player_index;
use crate::abilities::unarmed::berserk;
use crate::skills::archery;
use crate::skills::archery::config::ArcheryConfig;
use crate::skills::axes::{armor, effects};
use crate::skills::crossbows;
use crate::skills::crossbows::config::CrossbowsConfig;
use crate::skills::maces;
use crate::skills::maces::config::MacesConfig;
use crate::skills::skill_manager::{SkillManager, SkillType, from_pumpkin_uuid};
use crate::skills::spears;
use crate::skills::spears::config::SpearsConfig;
use crate::skills::swords;
use crate::skills::swords::config::SwordsConfig;
use crate::skills::taming;
use crate::skills::taming::config::TamingConfig;
use crate::skills::tridents;
use crate::skills::tridents::config::TridentsConfig;
use crate::skills::unarmed;
use crate::skills::{self, MeleeAttackKind, experience_for_damage};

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

    #[cfg(test)]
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
        let defender_player = defender.as_ref().map(|(player, _)| player);
        let target_is_player = defender_player.is_some();

        // A countered melee hit never lands, so it trains and triggers nothing for the attacker.
        if cause.is_melee_attack()
            && let Some((defender, defender_uuid)) = defender.as_ref()
            && data.damager_id != data.entity_id
            && swords::counter::try_counter(
                &self.swords.counter,
                defender,
                *defender_uuid,
                data.damager_id,
                data.damage,
            )
            .await
        {
            data.cancelled = true;
            if let Err(error) = event.set(data) {
                tracing::error!(%error, "Failed to cancel countered attack");
            }
            return;
        }

        if cause == AttackCause::Mob {
            taming::award_pet_combat_exp(
                &server,
                &data,
                defender.as_ref(),
                &self.taming.combat_experience,
            );
            return;
        }

        let Some((attacker, attacker_uuid)) = (match cause {
            AttackCause::Player | AttackCause::MaceSmash | AttackCause::Spear => (data.damager_id
                != data.entity_id)
                .then(|| player_index::get_player_with_uuid(&server, data.damager_id))
                .flatten(),
            AttackCause::Arrow | AttackCause::Trident => {
                resolve_ranged_shooter(&server, &data, defender.as_ref())
            }
            AttackCause::Mob | AttackCause::Other => None,
        }) else {
            return;
        };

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

        let melee_kind = match cause {
            AttackCause::Trident => {
                tridents::award_thrown_exp(
                    &attacker,
                    attacker_uuid,
                    data.damager_id,
                    data.damage,
                    target_is_player,
                    &self.tridents.experience,
                );
                return;
            }
            AttackCause::Arrow => {
                if !crossbows::try_award_arrow_exp(
                    &attacker,
                    attacker_uuid,
                    &data,
                    defender_player,
                    target_entity.as_ref(),
                    &self.crossbows.experience,
                ) {
                    archery::award_arrow_exp(
                        &attacker,
                        attacker_uuid,
                        data.damager_id,
                        data.damage,
                        target_is_player,
                        &self.archery.experience,
                    );
                }
                return;
            }
            AttackCause::Player => MeleeAttackKind::Player,
            AttackCause::MaceSmash => MeleeAttackKind::MaceSmash,
            AttackCause::Spear => MeleeAttackKind::Spear,
            AttackCause::Mob | AttackCause::Other => return,
        };

        let Some(skill) = skills::attack_skill(&attacker, melee_kind).await else {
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
                    } else if let Some(target) =
                        target_entity.as_ref().and_then(|entity| entity.as_living())
                    {
                        maces::cripple::try_cripple_living(
                            &self.maces.cripple,
                            &target,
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
        AttackCause, is_arrow_attack, is_mace_smash, is_mob_attack, is_player_attack,
        is_spear_attack, is_trident_attack,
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
}
