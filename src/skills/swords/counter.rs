//! Counter attack: a player holding a sword may negate a melee hit and send it back.

use pumpkin_plugin_api::common::Hand;
use pumpkin_plugin_api::{DamageType, Server, World};

use super::config::CounterConfig;
use super::is_sword;
use crate::skills::combat::Defender;
use crate::skills::skill_manager::{SkillManager, SkillType};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Counter {
    /// The hit is negated.
    Blocked,
    /// The hit is negated and dealt back to the attacker.
    Reflected,
}

/// Attempts a counter attack for a melee hit on `defender`, reflecting damage when rolled.
///
/// Checks cached level and RNG before resolving the host `Player` handle or item stack.
/// Returns `true` when the hit was countered and should be cancelled.
pub(crate) async fn try_counter(
    config: &CounterConfig,
    server: &Server,
    world: &World,
    defender: &mut Defender,
    attacker_id: i32,
    damage: f32,
) -> bool {
    let Some(counter) = roll_counter(config, server, defender).await else {
        return false;
    };
    if counter == Counter::Reflected {
        reflect_damage(world, attacker_id, damage).await;
    }
    true
}

/// Rolls the defender's counter attack, checking cached level and RNG before touching the host.
async fn roll_counter(
    config: &CounterConfig,
    server: &Server,
    defender: &mut Defender,
) -> Option<Counter> {
    let defender_uuid = defender.uuid()?;
    let level = match SkillManager::get_level_by_uuid(defender_uuid, SkillType::Swords) {
        Ok(level) => level,
        Err(error) => {
            tracing::error!(
                defender_id = defender.entity_id(),
                %error,
                "Failed to read swords level for counter"
            );
            return None;
        }
    };
    let counter = roll(config, level)?;
    let (player, _) = defender.resolve(server)?;
    let stack = player.get_item_in_hand(Hand::Right)?;
    is_sword(&stack.get_registry_key().await).then_some(counter)
}

/// Deals a countered hit back to the living entity that made it.
async fn reflect_damage(world: &World, attacker_id: i32, damage: f32) {
    if let Some(attacker) = world
        .get_entity_by_id(attacker_id)
        .and_then(|entity| entity.as_living())
    {
        // Damage dealt by a plugin has no attacker, so it cannot be countered again.
        attacker.damage(damage, DamageType::Thorns).await;
    }
}

/// Rolls a counter attack for a defender with this swords level.
fn roll(config: &CounterConfig, level: u32) -> Option<Counter> {
    let counter_chance = chance(config, level);
    let counter_roll = fastrand::f64();
    if counter_roll >= counter_chance {
        return None;
    }
    outcome(
        counter_chance,
        config.reflect_chance,
        counter_roll,
        fastrand::f64(),
    )
}

fn outcome(
    chance: f64,
    reflect_chance: f64,
    counter_roll: f64,
    reflect_roll: f64,
) -> Option<Counter> {
    if counter_roll >= chance {
        None
    } else if reflect_roll < reflect_chance {
        Some(Counter::Reflected)
    } else {
        Some(Counter::Blocked)
    }
}

/// Grows linearly from 0 at level 0 up to the configured level, then stays.
pub(crate) fn chance(config: &CounterConfig, level: u32) -> f64 {
    config.max_chance * f64::from(level.min(config.max_level)) / f64::from(config.max_level)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chance_grows_linearly_to_30_percent_at_level_100() {
        for (level, expected) in [(0, 0.0), (50, 0.15), (100, 0.30), (u32::MAX, 0.30)] {
            assert!((chance(&CounterConfig::default(), level) - expected).abs() < 1e-9);
        }
    }

    #[test]
    fn reflects_countered_hits_by_the_reflect_chance() {
        assert_eq!(outcome(0.0, 0.5, 0.0, 0.0), None);
        assert_eq!(outcome(0.3, 0.5, 0.31, 0.0), None);
        assert_eq!(outcome(0.3, 0.5, 0.29, 0.49), Some(Counter::Reflected));
        assert_eq!(outcome(0.3, 0.5, 0.29, 0.5), Some(Counter::Blocked));
        assert_eq!(outcome(0.3, 0.0, 0.29, 0.0), Some(Counter::Blocked));
    }
}
