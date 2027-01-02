use std::sync::Arc;

use pumpkin_plugin_api::events::{
    EntityDamageByEntityEvent, EventHandler, EventPriority, EventRef,
};
use pumpkin_plugin_api::{Context, Server};

use super::player_index;
use crate::skills::combat::{self, AttackCause, Defender, MeleeHit, MeleeSkill, RangedHit};
use crate::skills::{archery, axes, crossbows, maces, spears, swords, taming, tridents, unarmed};
use crate::state::PluginState;

pub(crate) fn register(context: &Context, state: Arc<PluginState>) {
    // Run after PvP/region protection plugins cancel combat so XP and combat side effects only apply to live hits.
    context.register_event_handler(EntityDamageByEntity { state }, EventPriority::Highest, true);
}

struct EntityDamageByEntity {
    state: Arc<PluginState>,
}

// FIXME(pumpkin-upstream): Upstream Pumpkin exposes `EntityDamageByEntityEvent::cause` as a
// `Debug`-formatted `DamageType { ... }` string instead of a typed `DamageType` enum, so we
// parse `message_id` out of that string here until upstream fixes the event API.
fn parse_attack_cause(cause: &str) -> AttackCause {
    if !cause.starts_with("DamageType {") {
        return AttackCause::Other;
    }
    let Some(rest) = cause.split("message_id: \"").nth(1) else {
        return AttackCause::Other;
    };
    let Some((id, _)) = rest.split_once("\",") else {
        return AttackCause::Other;
    };
    match id {
        "player" => AttackCause::Player,
        "mace_smash" => AttackCause::MaceSmash,
        "spear" => AttackCause::Spear,
        "mob" => AttackCause::Mob,
        "arrow" => AttackCause::Arrow,
        "trident" => AttackCause::Trident,
        _ => AttackCause::Other,
    }
}

impl EventHandler<EntityDamageByEntityEvent> for EntityDamageByEntity {
    async fn handle(&self, server: Server, event: EventRef<'_, EntityDamageByEntityEvent>) {
        if !player_index::has_online_players() {
            return;
        }
        let Ok(mut data) = event.get() else {
            return;
        };
        if data.cancelled
            || !data.damage.is_finite()
            || data.damage <= 0.0
            || data.damager_id == data.entity_id
        {
            return;
        }
        let cause = parse_attack_cause(&data.cause);
        if cause == AttackCause::Other {
            return;
        }

        let mut defender = Defender::lookup(data.entity_id);

        if cause.is_melee_attack()
            && defender.is_player()
            && swords::counter::try_counter(
                &self.state.combat.swords.counter,
                &server,
                &data.target_world,
                &mut defender,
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

        match cause {
            AttackCause::Mob => {
                taming::on_mob_attack(&server, &data, &mut defender, &self.state.combat.taming);
            }

            AttackCause::Arrow | AttackCause::Trident => {
                let Some((shooter, shooter_uuid)) =
                    combat::resolve_ranged_shooter(&server, &data, defender.uuid())
                else {
                    return;
                };
                let Some(target) =
                    combat::resolve_target(&server, &data.target_world, &mut defender)
                else {
                    return;
                };
                let hit = RangedHit {
                    shooter: &shooter,
                    shooter_uuid,
                    projectile_id: data.damager_id,
                    target,
                    target_world: &data.target_world,
                    damage: data.damage,
                };
                if cause == AttackCause::Trident {
                    tridents::award_thrown_exp(&hit, &self.state.combat.tridents.experience);
                } else if !crossbows::try_award_arrow_exp(
                    &hit,
                    &self.state.combat.crossbows.experience,
                ) {
                    archery::award_arrow_exp(&hit, &self.state.combat.archery.experience);
                }
            }

            AttackCause::Player | AttackCause::MaceSmash | AttackCause::Spear => {
                let Some((attacker, attacker_uuid)) =
                    player_index::get_player_with_uuid(&server, data.damager_id)
                else {
                    return;
                };
                let Some(target) =
                    combat::resolve_target(&server, &data.target_world, &mut defender)
                else {
                    return;
                };
                let Some(melee_kind) = cause.melee_kind() else {
                    return;
                };
                let Some(melee_skill) = combat::attack_skill(&attacker, melee_kind).await else {
                    return;
                };

                let hit = MeleeHit {
                    attacker: &attacker,
                    attacker_uuid,
                    attacker_entity_id: data.damager_id,
                    target,
                    damage: data.damage,
                };

                let final_damage = match melee_skill {
                    MeleeSkill::Axes => axes::try_melee_hit(&hit).await,
                    MeleeSkill::Unarmed => unarmed::try_melee_hit(&hit).await,
                    MeleeSkill::Swords => swords::try_melee_hit(&hit, &self.state.combat.swords),
                    MeleeSkill::Maces => maces::try_melee_hit(&hit, &self.state.combat.maces).await,
                    MeleeSkill::Spears => {
                        spears::try_melee_hit(&hit, &self.state.combat.spears).await
                    }
                    MeleeSkill::Tridents => {
                        tridents::try_melee_hit(&hit, &self.state.combat.tridents)
                    }
                };

                if final_damage != data.damage {
                    data.damage = final_damage;
                    if let Err(error) = event.set(data) {
                        tracing::error!(%error, "Failed to apply combat damage changes");
                    }
                }
            }

            AttackCause::Other => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::parse_attack_cause;
    use crate::skills::combat::{AttackCause, MeleeAttackKind};

    fn is_player_attack(cause: &str) -> bool {
        parse_attack_cause(cause) == AttackCause::Player
    }

    fn is_mace_smash(cause: &str) -> bool {
        parse_attack_cause(cause) == AttackCause::MaceSmash
    }

    fn is_spear_attack(cause: &str) -> bool {
        parse_attack_cause(cause) == AttackCause::Spear
    }

    fn is_mob_attack(cause: &str) -> bool {
        parse_attack_cause(cause) == AttackCause::Mob
    }

    fn is_arrow_attack(cause: &str) -> bool {
        parse_attack_cause(cause) == AttackCause::Arrow
    }

    fn is_trident_attack(cause: &str) -> bool {
        parse_attack_cause(cause) == AttackCause::Trident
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
        assert!(!parse_attack_cause(ARROW_CAUSE).is_melee_attack());
        assert!(parse_attack_cause(ARROW_CAUSE).melee_kind().is_none());

        assert!(is_trident_attack(TRIDENT_CAUSE));
        assert!(!is_arrow_attack(TRIDENT_CAUSE));
        assert!(!parse_attack_cause(TRIDENT_CAUSE).is_melee_attack());
        assert!(parse_attack_cause(TRIDENT_CAUSE).melee_kind().is_none());

        assert_eq!(
            parse_attack_cause(PLAYER_CAUSE).melee_kind(),
            Some(MeleeAttackKind::Player)
        );
        assert_eq!(
            parse_attack_cause(MACE_SMASH_CAUSE).melee_kind(),
            Some(MeleeAttackKind::MaceSmash)
        );
        assert_eq!(
            parse_attack_cause(SPEAR_CAUSE).melee_kind(),
            Some(MeleeAttackKind::Spear)
        );
        assert!(is_mob_attack(
            &PLAYER_CAUSE.replace("\"player\"", "\"mob\"")
        ));
        assert!(
            parse_attack_cause(&PLAYER_CAUSE.replace("\"player\"", "\"mob\"")).is_melee_attack()
        );
        for message_id in ["mob", "arrow", "trident", "explosion.player", "thorns"] {
            let cause = PLAYER_CAUSE.replace("\"player\"", &format!("\"{message_id}\""));
            assert!(!is_player_attack(&cause));
            assert!(!is_mace_smash(&cause));
            assert!(!is_spear_attack(&cause));
        }
    }
}
