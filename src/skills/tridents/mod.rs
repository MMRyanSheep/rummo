pub(crate) mod config;

use pumpkin_plugin_api::Player;

use crate::skills::skill_manager::{SkillManager, SkillType};
use crate::vanilla_key;

use self::config::{TridentsConfig, TridentsExperienceConfig};
use crate::skills::combat::MeleeHit;

const PVE_EXPERIENCE_MULTIPLIER: f64 = 0.5;

pub(crate) fn is_trident(key: &str) -> bool {
    vanilla_key(key) == Some("trident")
}

/// Tridents experience awarded for one melee or thrown trident hit, scaled by damage and PvP/PvE.
pub(crate) fn experience_for_damage(
    config: &TridentsExperienceConfig,
    damage: f32,
    target_is_player: bool,
) -> u32 {
    if !damage.is_finite()
        || damage <= 0.0
        || !config.multiplier.is_finite()
        || config.multiplier <= 0.0
        || !config.max_damage.is_finite()
        || config.max_damage <= 0.0
    {
        return 0;
    }
    let capped = f64::from(damage.min(config.max_damage));
    let pve_scale = if target_is_player {
        1.0
    } else {
        PVE_EXPERIENCE_MULTIPLIER
    };
    let scaled = capped * f64::from(config.multiplier) * pve_scale;
    if !scaled.is_finite() || scaled <= 0.0 {
        return 0;
    }
    scaled.floor().min(f64::from(u32::MAX)) as u32
}

/// Awards Tridents melee experience and returns the damage unchanged.
pub(crate) fn try_melee_hit(hit: &MeleeHit<'_>, config: &TridentsConfig) -> f32 {
    let experience = experience_for_damage(&config.experience, hit.damage, hit.target.is_player());
    if experience > 0
        && let Err(error) = SkillManager::add_exp_with_uuid(
            hit.attacker,
            hit.attacker_uuid,
            SkillType::Tridents,
            experience,
        )
    {
        tracing::error!(
            attacker_id = hit.attacker_entity_id,
            skill = SkillType::Tridents.id(),
            %error,
            "Failed to add combat experience"
        );
    }
    hit.damage
}

/// Awards Tridents experience to a thrown trident's online owner for a hit against a valid target.
pub(crate) fn award_thrown_exp(
    thrower: &Player,
    thrower_uuid: u128,
    damager_id: i32,
    damage: f32,
    target_is_player: bool,
    config: &TridentsExperienceConfig,
) {
    let experience = experience_for_damage(config, damage, target_is_player);
    if experience == 0 {
        return;
    }
    if let Err(error) =
        SkillManager::add_exp_with_uuid(thrower, thrower_uuid, SkillType::Tridents, experience)
    {
        tracing::error!(
            damager_id,
            %error,
            "Failed to add tridents experience"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_only_vanilla_tridents() {
        for key in ["minecraft:trident", "trident"] {
            assert!(is_trident(key), "{key}");
        }
        for key in [
            "minecraft:diamond_spear",
            "minecraft:diamond_sword",
            "minecraft:mace",
            "minecraft:bow",
            "minecraft:crossbow",
            "minecraft:air",
            "custom:trident",
        ] {
            assert!(!is_trident(key), "{key}");
        }
    }

    #[test]
    fn calculates_trident_experience_from_damage_and_target_kind() {
        let default = TridentsExperienceConfig::default();

        for (damage, pvp, pve) in [
            (0.9, 0, 0),
            (1.0, 1, 0),
            (2.0, 2, 1),
            (8.0, 8, 4),
            (9.0, 9, 4),
            (99.9, 99, 49),
            (100.0, 100, 50),
            (250.0, 100, 50),
            (f32::MAX, 100, 50),
            (0.0, 0, 0),
            (-2.0, 0, 0),
        ] {
            assert_eq!(
                experience_for_damage(&default, damage, true),
                pvp,
                "pvp {damage}"
            );
            assert_eq!(
                experience_for_damage(&default, damage, false),
                pve,
                "pve {damage}"
            );
        }

        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            for target_is_player in [true, false] {
                assert_eq!(experience_for_damage(&default, bad, target_is_player), 0);
            }
        }

        let tuned = TridentsExperienceConfig {
            multiplier: 2.5,
            max_damage: 20.0,
        };
        assert_eq!(experience_for_damage(&tuned, 8.0, true), 20);
        assert_eq!(experience_for_damage(&tuned, 8.0, false), 10);
        assert_eq!(experience_for_damage(&tuned, 50.0, true), 50);
        assert_eq!(experience_for_damage(&tuned, 50.0, false), 25);

        let disabled = TridentsExperienceConfig {
            multiplier: 0.0,
            max_damage: 100.0,
        };
        assert_eq!(experience_for_damage(&disabled, 10.0, true), 0);
        assert_eq!(experience_for_damage(&disabled, 10.0, false), 0);
    }
}
