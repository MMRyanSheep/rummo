use pumpkin_plugin_api::common::Hand;
use pumpkin_plugin_api::events::{
    EntityDamageByEntityEvent, EventHandler, EventPriority, EventRef,
};
use pumpkin_plugin_api::{Context, DamageType, EntityType, ItemStack, Player, Server};

use super::player_index;
use crate::abilities::unarmed::berserk;
use crate::skills::axes::{armor, effects, is_axe};
use crate::skills::experience_for_damage;
use crate::skills::maces::{self, is_mace};
use crate::skills::skill_manager::{SkillManager, SkillType};
use crate::skills::swords::config::{CounterConfig, SwordsConfig};
use crate::skills::swords::counter::{self, Counter};
use crate::skills::swords::{self, is_sword};
use crate::skills::unarmed;
use crate::vanilla_key;

pub(crate) fn register(context: &Context, swords: SwordsConfig) {
    context.register_event_handler(CombatAttack { swords }, EventPriority::Normal, true);
}

struct CombatAttack {
    swords: SwordsConfig,
}

impl EventHandler<EntityDamageByEntityEvent> for CombatAttack {
    async fn handle(&self, server: Server, event: EventRef<'_, EntityDamageByEntityEvent>) {
        let Ok(mut data) = event.get() else {
            return;
        };
        let player_attack = is_player_attack(&data.cause) || is_mace_smash(&data.cause);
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

        let stack = attacker.get_item_in_hand(Hand::Right);
        let Some(skill) = attack_skill(stack.as_ref(), &data.cause).await else {
            return;
        };

        let target_is_player = defender.is_some();
        let experience = match skill {
            SkillType::Maces => {
                if data.damager_id != data.entity_id
                    && (target_is_player
                        || data
                            .target_world
                            .get_entity_by_id(data.entity_id)
                            .is_some_and(|entity| {
                                entity.is_living() && entity.get_type() != EntityType::ArmorStand
                            }))
                {
                    maces::experience_for_damage(data.damage, target_is_player)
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
            SkillType::Maces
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

/// The combat skill trained by the held stack, if any.
async fn attack_skill(stack: Option<&ItemStack>, cause: &str) -> Option<SkillType> {
    let Some(stack) = stack else {
        return (!is_mace_smash(cause)).then_some(SkillType::Unarmed);
    };
    let key = stack.get_registry_key().await;
    if is_mace_smash(cause) {
        return is_mace(&key).then_some(SkillType::Maces);
    }
    // Custom items yield `None` here and train nothing.
    match vanilla_key(&key) {
        Some("air") => Some(SkillType::Unarmed),
        Some(id) if is_axe(id) => Some(SkillType::Axes),
        Some(id) if is_sword(id) => Some(SkillType::Swords),
        Some(id) if is_mace(id) => Some(SkillType::Maces),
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

fn is_mob_attack(cause: &str) -> bool {
    cause.starts_with("DamageType {") && cause.contains("message_id: \"mob\",")
}

#[cfg(test)]
mod tests {
    use super::{is_mace_smash, is_mob_attack, is_player_attack};

    #[test]
    fn recognizes_player_melee_and_mace_smash_damage_in_the_host_event() {
        let player_cause = r#"DamageType { death_message_type: Default, exhaustion: 0.1, effects: None, message_id: "player", scaling: WhenCausedByLivingNonPlayer, id: 34 }"#;
        let mace_smash_cause = r#"DamageType { death_message_type: Default, exhaustion: 0.1, effects: None, message_id: "mace_smash", scaling: WhenCausedByLivingNonPlayer, id: 26 }"#;

        assert!(is_player_attack(player_cause));
        assert!(!is_mace_smash(player_cause));
        assert!(!is_mob_attack(player_cause));

        assert!(is_mace_smash(mace_smash_cause));
        assert!(!is_player_attack(mace_smash_cause));
        assert!(!is_mob_attack(mace_smash_cause));

        assert!(is_mob_attack(
            &player_cause.replace("\"player\"", "\"mob\"")
        ));
        for message_id in ["mob", "arrow", "trident", "explosion.player", "thorns"] {
            let cause = player_cause.replace("\"player\"", &format!("\"{message_id}\""));
            assert!(!is_player_attack(&cause));
            assert!(!is_mace_smash(&cause));
        }
    }
}
