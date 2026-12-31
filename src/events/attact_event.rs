use pumpkin_plugin_api::events::{
    EntityDamageByEntityEvent, EventHandler, EventPriority, EventRef,
};
use pumpkin_plugin_api::{Context, EntityType, Player, Server};

use super::player_index;
use crate::skills::combat::{self, CombatConfig, CombatTarget, MeleeAttackKind, MeleeHit};
use crate::skills::skill_manager::{SkillType, from_pumpkin_uuid};
use crate::skills::{archery, axes, crossbows, maces, spears, swords, taming, tridents, unarmed};

pub(crate) fn register(context: &Context, config: CombatConfig) {
    context.register_event_handler(CombatAttack(config), EventPriority::Normal, true);
}

struct CombatAttack(CombatConfig);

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

    fn is_melee_attack(self) -> bool {
        matches!(
            self,
            Self::Player | Self::MaceSmash | Self::Spear | Self::Mob
        )
    }
}

impl EventHandler<EntityDamageByEntityEvent> for CombatAttack {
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
            && swords::counter::try_counter(
                &self.0.swords.counter,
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
                &self.0.taming.combat_experience,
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

        let target_entity = if defender.is_some() {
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
        let target = match (defender.as_ref(), target_entity.as_ref()) {
            (Some((player, uuid)), _) => CombatTarget::Player {
                player,
                uuid: *uuid,
            },
            (None, Some(entity)) => CombatTarget::Living(entity),
            (None, None) => return,
        };

        let melee_kind = match cause {
            AttackCause::Trident => {
                tridents::award_thrown_exp(
                    &attacker,
                    attacker_uuid,
                    data.damager_id,
                    data.damage,
                    target.is_player(),
                    &self.0.tridents.experience,
                );
                return;
            }
            AttackCause::Arrow => {
                if !crossbows::try_award_arrow_exp(
                    &attacker,
                    attacker_uuid,
                    &data,
                    target.as_player(),
                    target.as_living(),
                    &self.0.crossbows.experience,
                ) {
                    archery::award_arrow_exp(
                        &attacker,
                        attacker_uuid,
                        data.damager_id,
                        data.damage,
                        target.is_player(),
                        &self.0.archery.experience,
                    );
                }
                return;
            }
            AttackCause::Player => MeleeAttackKind::Player,
            AttackCause::MaceSmash => MeleeAttackKind::MaceSmash,
            AttackCause::Spear => MeleeAttackKind::Spear,
            AttackCause::Mob | AttackCause::Other => return,
        };

        let Some(skill) = combat::attack_skill(&attacker, melee_kind).await else {
            return;
        };

        let hit = MeleeHit {
            attacker: &attacker,
            attacker_uuid,
            attacker_entity_id: data.damager_id,
            target,
            damage: data.damage,
        };

        let final_damage = match skill {
            SkillType::Axes => axes::try_melee_hit(&hit).await,
            SkillType::Unarmed => unarmed::try_melee_hit(&hit).await,
            SkillType::Swords => swords::try_melee_hit(&hit, &self.0.swords),
            SkillType::Maces => maces::try_melee_hit(&hit, &self.0.maces).await,
            SkillType::Spears => spears::try_melee_hit(&hit, &self.0.spears).await,
            SkillType::Tridents => tridents::try_melee_hit(&hit, &self.0.tridents),
            SkillType::Mining
            | SkillType::Forging
            | SkillType::Acrobatics
            | SkillType::Woodcutting
            | SkillType::Herbalism
            | SkillType::Alchemy
            | SkillType::Excavation
            | SkillType::Taming
            | SkillType::Archery
            | SkillType::Crossbows => hit.damage,
        };

        if final_damage != data.damage {
            data.damage = final_damage;
            if let Err(error) = event.set(data) {
                tracing::error!(%error, "Failed to apply combat damage changes");
            }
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
mod tests {
    use super::AttackCause;

    impl AttackCause {
        fn is_player_attack(self) -> bool {
            matches!(self, Self::Player | Self::MaceSmash | Self::Spear)
        }
    }

    fn is_player_attack(cause: &str) -> bool {
        AttackCause::parse(cause) == AttackCause::Player
    }

    fn is_mace_smash(cause: &str) -> bool {
        AttackCause::parse(cause) == AttackCause::MaceSmash
    }

    fn is_spear_attack(cause: &str) -> bool {
        AttackCause::parse(cause) == AttackCause::Spear
    }

    fn is_mob_attack(cause: &str) -> bool {
        AttackCause::parse(cause) == AttackCause::Mob
    }

    fn is_arrow_attack(cause: &str) -> bool {
        AttackCause::parse(cause) == AttackCause::Arrow
    }

    fn is_trident_attack(cause: &str) -> bool {
        AttackCause::parse(cause) == AttackCause::Trident
    }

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
