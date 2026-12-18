use pumpkin_plugin_api::common::Hand;
use pumpkin_plugin_api::events::{
    EntityDamageByEntityEvent, EventHandler, EventPriority, EventRef,
};
use pumpkin_plugin_api::{Context, DamageType, EntityType, Player, Server};

use super::player_index;
use crate::abilities::unarmed::berserk;
use crate::skills::axes::{armor, effects, is_axe};
use crate::skills::experience_for_damage;
use crate::skills::maces::config::MacesConfig;
use crate::skills::maces::{self, is_mace};
use crate::skills::skill_manager::{SkillManager, SkillType};
use crate::skills::spears::{self, is_spear};
use crate::skills::swords::config::{CounterConfig, SwordsConfig};
use crate::skills::swords::counter::{self, Counter};
use crate::skills::swords::{self, is_sword};
use crate::skills::unarmed;
use crate::vanilla_key;

const SPEAR_EXPRIENCE_MULTIPLIER: f64 = 5.4;
pub(crate) fn register(context: &Context, swords: SwordsConfig, maces: MacesConfig) {
    context.register_event_handler(CombatAttack { swords, maces }, EventPriority::Normal, true);
}

struct CombatAttack {
    swords: SwordsConfig,
    maces: MacesConfig,
}

impl EventHandler<EntityDamageByEntityEvent> for CombatAttack {
    async fn handle(&self, server: Server, event: EventRef<'_, EntityDamageByEntityEvent>) {
        let Ok(mut data) = event.get() else {
            return;
        };
        let player_attack = is_player_attack(&data.cause)
            || is_mace_smash(&data.cause)
            || is_spear_attack(&data.cause);
        if data.cancelled
            || !(player_attack || is_mob_attack(&data.cause))
            || !data.damage.is_finite()
            || data.damage <= 0.0
        {
            return;
        }

        let defender = player_index::get_player(&server, data.entity_id);
        // A countered hit never lands, so it trains and triggers nothing for the attacker.
        if let Some(defender) = defender.as_ref()
            && data.damager_id != data.entity_id
            && let Some(counter) = roll_counter(&self.swords.counter, defender).await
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
        // Mob hits only matter for the counter above.
        if !player_attack {
            return;
        }
        let Some(attacker) = player_index::get_player(&server, data.damager_id) else {
            return;
        };

        let Some(skill) = attack_skill(&attacker, &data.cause).await else {
            return;
        };

        let target_is_player = defender.is_some();
        let target_living = if matches!(skill, SkillType::Maces | SkillType::Spears)
            && data.damager_id != data.entity_id
            && !target_is_player
        {
            data.target_world
                .get_entity_by_id(data.entity_id)
                .filter(|entity| entity.get_type() != EntityType::ArmorStand)
                .and_then(|entity| entity.as_living())
        } else {
            None
        };
        let valid_living_target =
            data.damager_id != data.entity_id && (target_is_player || target_living.is_some());
        let experience = match skill {
            SkillType::Maces => {
                if valid_living_target {
                    maces::experience_for_damage(data.damage, target_is_player)
                } else {
                    0
                }
            }
            SkillType::Spears => {
                if valid_living_target {
                    spears::experience_for_damage(data.damage, target_is_player)
                } else {
                    0
                }
            }
            _ => experience_for_damage(data.damage, target_is_player),
        };
        if experience > 0
            && let Err(error) = SkillManager::add_exp(&attacker, skill, experience)
        {
            tracing::error!(attacker_id = data.damager_id, skill = skill.id(), %error, "Failed to add combat experience");
        }

        let original_damage = data.damage;
        match skill {
            SkillType::Axes => {
                data.damage = apply_axe_effects(&attacker, defender.as_ref(), data.damage).await;
            }
            SkillType::Unarmed => {
                match SkillManager::get_skill(&attacker, SkillType::Unarmed) {
                    Ok(skill) => {
                        data.damage = unarmed::effects::add_bonus_damage(data.damage, skill.level);
                        if let Some(target) = defender.as_ref() {
                            unarmed::disarm::try_disarm(target, skill.level).await;
                        }
                    }
                    Err(error) => {
                        tracing::error!(attacker_id = data.damager_id, %error, "Failed to read unarmed level");
                    }
                }
                data.damage = berserk::boost_damage(&attacker, data.damage);
            }
            SkillType::Swords => match SkillManager::get_skill(&attacker, SkillType::Swords) {
                Ok(skill) => {
                    data.damage = swords::effects::add_bonus_damage(data.damage, skill.level);
                    if let Some(target) = defender.as_ref() {
                        swords::rupture_manager::try_rupture(
                            &self.swords.rupture,
                            target,
                            skill.level,
                        );
                    }
                }
                Err(error) => {
                    tracing::error!(attacker_id = data.damager_id, %error, "Failed to read swords level");
                }
            },
            SkillType::Maces if valid_living_target => {
                match SkillManager::get_skill(&attacker, SkillType::Maces) {
                    Ok(skill) => {
                        data.damage = maces::crush::add_bonus_damage(
                            &self.maces.crush,
                            data.damage,
                            skill.level,
                            target_is_player,
                        );
                        if let Some(target) = defender.as_ref() {
                            maces::cripple::try_cripple_player(
                                &self.maces.cripple,
                                target,
                                skill.level,
                                maces::cripple::FULL_ATTACK_STRENGTH,
                            )
                            .await;
                        } else if let Some(target) = target_living.as_ref() {
                            maces::cripple::try_cripple_living(
                                &self.maces.cripple,
                                target,
                                skill.level,
                                maces::cripple::FULL_ATTACK_STRENGTH,
                            )
                            .await;
                        }
                    }
                    Err(error) => {
                        tracing::error!(attacker_id = data.damager_id, %error, "Failed to read maces level");
                    }
                }
            }
            SkillType::Maces
            | SkillType::Spears
            | SkillType::Mining
            | SkillType::Forging
            | SkillType::Acrobatics
            | SkillType::Woodcutting
            | SkillType::Herbalism
            | SkillType::Alchemy => {}
        }

        if data.damage != original_damage
            && let Err(error) = event.set(data)
        {
            tracing::error!(%error, "Failed to apply combat damage changes");
        }
    }
}

/// The combat skill trained by the attack, based on the damage cause and held weapon.
async fn attack_skill(attacker: &Player, cause: &str) -> Option<SkillType> {
    let main_key = match attacker.get_item_in_hand(Hand::Right) {
        Some(stack) => Some(stack.get_registry_key().await),
        None => None,
    };
    if is_spear_attack(cause) {
        if main_key.as_deref().is_some_and(is_spear) {
            return Some(SkillType::Spears);
        }
        let off_key = match attacker.get_item_in_hand(Hand::Left) {
            Some(stack) => Some(stack.get_registry_key().await),
            None => None,
        };
        return resolve_attack_skill(main_key.as_deref(), off_key.as_deref(), cause);
    }
    resolve_attack_skill(main_key.as_deref(), None, cause)
}

fn resolve_attack_skill(
    main_key: Option<&str>,
    off_key: Option<&str>,
    cause: &str,
) -> Option<SkillType> {
    if is_spear_attack(cause) {
        return (main_key.is_some_and(is_spear) || off_key.is_some_and(is_spear))
            .then_some(SkillType::Spears);
    }
    let Some(key) = main_key else {
        return (!is_mace_smash(cause)).then_some(SkillType::Unarmed);
    };
    if is_mace_smash(cause) {
        return is_mace(key).then_some(SkillType::Maces);
    }
    // Custom items yield `None` here and train nothing.
    match vanilla_key(key) {
        Some("air") => Some(SkillType::Unarmed),
        Some(id) if is_axe(id) => Some(SkillType::Axes),
        Some(id) if is_sword(id) => Some(SkillType::Swords),
        Some(id) if is_mace(id) => Some(SkillType::Maces),
        Some(id) if is_spear(id) => Some(SkillType::Spears),
        _ => None,
    }
}

/// Rolls the defender's counter attack, which needs a sword in the main hand.
async fn roll_counter(config: &CounterConfig, defender: &Player) -> Option<Counter> {
    let stack = defender.get_item_in_hand(Hand::Right)?;
    if !is_sword(&stack.get_registry_key().await) {
        return None;
    }
    match SkillManager::get_skill(defender, SkillType::Swords) {
        Ok(skill) => counter::roll(config, skill.level),
        Err(error) => {
            tracing::error!(defender_id = defender.as_entity().get_id(), %error, "Failed to read swords level for counter");
            None
        }
    }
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

/// Rolls the axe critical hit and armor wear, returning the damage to deal.
async fn apply_axe_effects(attacker: &Player, target: Option<&Player>, damage: f32) -> f32 {
    match SkillManager::get_skill(attacker, SkillType::Axes) {
        Ok(skill) => {
            let damage = effects::multiply_damage(damage, target.is_some(), skill.level);
            if let Some(target) = target {
                armor::wear_player_armor(target, skill.level).await;
            }
            damage
        }
        Err(error) => {
            tracing::error!(attacker_id = attacker.as_entity().get_id(), %error, "Failed to read axes level for critical hit");
            damage
        }
    }
}

fn is_player_attack(cause: &str) -> bool {
    // Pumpkin's host formats its native DamageType with Debug.
    cause.starts_with("DamageType {") && cause.contains("message_id: \"player\",")
}

fn is_mace_smash(cause: &str) -> bool {
    cause.starts_with("DamageType {") && cause.contains("message_id: \"mace_smash\",")
}

fn is_spear_attack(cause: &str) -> bool {
    cause.starts_with("DamageType {") && cause.contains("message_id: \"spear\",")
}

fn is_mob_attack(cause: &str) -> bool {
    cause.starts_with("DamageType {") && cause.contains("message_id: \"mob\",")
}

#[cfg(test)]
mod tests {
    use super::{
        SkillType, is_mace_smash, is_mob_attack, is_player_attack, is_spear_attack,
        resolve_attack_skill,
    };

    const PLAYER_CAUSE: &str = r#"DamageType { death_message_type: Default, exhaustion: 0.1, effects: None, message_id: "player", scaling: WhenCausedByLivingNonPlayer, id: 34 }"#;
    const MACE_SMASH_CAUSE: &str = r#"DamageType { death_message_type: Default, exhaustion: 0.1, effects: None, message_id: "mace_smash", scaling: WhenCausedByLivingNonPlayer, id: 26 }"#;
    const SPEAR_CAUSE: &str = r#"DamageType { death_message_type: Default, exhaustion: 0.1, effects: None, message_id: "spear", scaling: WhenCausedByLivingNonPlayer, id: 37 }"#;

    #[test]
    fn recognizes_player_melee_mace_smash_and_spear_damage_in_the_host_event() {
        assert!(is_player_attack(PLAYER_CAUSE));
        assert!(!is_mace_smash(PLAYER_CAUSE));
        assert!(!is_spear_attack(PLAYER_CAUSE));
        assert!(!is_mob_attack(PLAYER_CAUSE));

        assert!(is_mace_smash(MACE_SMASH_CAUSE));
        assert!(!is_player_attack(MACE_SMASH_CAUSE));
        assert!(!is_spear_attack(MACE_SMASH_CAUSE));
        assert!(!is_mob_attack(MACE_SMASH_CAUSE));

        assert!(is_spear_attack(SPEAR_CAUSE));
        assert!(!is_player_attack(SPEAR_CAUSE));
        assert!(!is_mace_smash(SPEAR_CAUSE));
        assert!(!is_mob_attack(SPEAR_CAUSE));

        assert!(is_mob_attack(
            &PLAYER_CAUSE.replace("\"player\"", "\"mob\"")
        ));
        for message_id in ["mob", "arrow", "trident", "explosion.player", "thorns"] {
            let cause = PLAYER_CAUSE.replace("\"player\"", &format!("\"{message_id}\""));
            assert!(!is_player_attack(&cause));
            assert!(!is_mace_smash(&cause));
            assert!(!is_spear_attack(&cause));
        }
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
