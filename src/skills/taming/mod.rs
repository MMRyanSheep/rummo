pub(crate) mod config;

use pumpkin_plugin_api::events::EntityDamageByEntityEvent;
use pumpkin_plugin_api::uuid::Uuid;
use pumpkin_plugin_api::{EntityType, MobData, Server, WolfData};

use self::config::{CombatExperienceConfig, TamingConfig};
use crate::events::player_index;
use crate::skills::combat::{self, Defender};
use crate::skills::skill_manager::{SkillManager, SkillType, from_pumpkin_uuid};

const PVE_EXPERIENCE_MULTIPLIER: f64 = 0.5;

/// Resolves the owner UUID of a tamed wolf from its `WolfData`.
pub(crate) const fn tamed_wolf_owner(wolf: &WolfData) -> Option<Uuid> {
    if !wolf.is_tamed {
        return None;
    }
    wolf.owner
}

/// Taming experience awarded to a pet's owner for one pet combat hit.
pub(crate) fn experience_for_pet_damage(
    config: &CombatExperienceConfig,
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

/// Handles a mob melee attack for Taming (currently awarding pet combat XP for tamed wolves).
pub(crate) fn on_mob_attack(
    server: &Server,
    data: &EntityDamageByEntityEvent,
    defender: &mut Defender,
    config: &TamingConfig,
) {
    award_pet_combat_exp(server, data, defender, &config.combat_experience);
}

/// Awards Taming experience to a tamed wolf's online owner when the wolf damages a valid target.
fn award_pet_combat_exp(
    server: &Server,
    data: &EntityDamageByEntityEvent,
    defender: &mut Defender,
    config: &CombatExperienceConfig,
) {
    if data.damager_id == data.entity_id
        || experience_for_pet_damage(config, data.damage, true) == 0
    {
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
    let Some(owner_pumpkin_uuid) = tamed_wolf_owner(&wolf_data) else {
        return;
    };
    let owner_uuid = from_pumpkin_uuid(owner_pumpkin_uuid);
    if defender.uuid() == Some(owner_uuid) {
        return;
    }
    let Some((owner, owner_entity_id)) = player_index::get_player_by_uuid(server, owner_uuid)
    else {
        return;
    };
    if owner_entity_id == data.entity_id {
        return;
    }

    let Some(target) = combat::resolve_target(server, &data.target_world, defender) else {
        return;
    };

    let experience = experience_for_pet_damage(config, data.damage, target.is_player());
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

#[cfg(test)]
mod tests {
    use pumpkin_plugin_api::DyeColor;

    use super::*;

    fn wolf_data(is_tamed: bool, owner: Option<Uuid>) -> WolfData {
        WolfData {
            is_tamed,
            owner,
            is_sitting: false,
            collar_color: DyeColor::Red,
            is_angry: false,
            is_begging: false,
        }
    }

    #[test]
    fn resolves_owner_only_for_tamed_wolves_with_owner() {
        use crate::skills::skill_manager::from_pumpkin_uuid;

        let owner = Uuid { high: 1, low: 2 };
        let expected = from_pumpkin_uuid(owner);
        assert_eq!(
            tamed_wolf_owner(&wolf_data(true, Some(owner))).map(from_pumpkin_uuid),
            Some(expected)
        );
        assert_eq!(
            tamed_wolf_owner(&wolf_data(false, Some(owner))).map(from_pumpkin_uuid),
            None
        );
        assert_eq!(
            tamed_wolf_owner(&wolf_data(true, None)).map(from_pumpkin_uuid),
            None
        );
        assert_eq!(
            tamed_wolf_owner(&wolf_data(false, None)).map(from_pumpkin_uuid),
            None
        );
    }

    #[test]
    fn calculates_pet_combat_experience_with_cap_and_scaling() {
        let default = CombatExperienceConfig::default();
        for (damage, pvp, pve) in [
            (0.9, 0, 0),
            (1.0, 1, 0),
            (2.0, 2, 1),
            (4.0, 4, 2),
            (5.9, 5, 2),
            (99.9, 99, 49),
            (100.0, 100, 50),
            (250.0, 100, 50),
            (f32::MAX, 100, 50),
            (0.0, 0, 0),
            (-1.5, 0, 0),
        ] {
            assert_eq!(
                experience_for_pet_damage(&default, damage, true),
                pvp,
                "pvp {damage}"
            );
            assert_eq!(
                experience_for_pet_damage(&default, damage, false),
                pve,
                "pve {damage}"
            );
        }

        for target_is_player in [true, false] {
            assert_eq!(
                experience_for_pet_damage(&default, f32::NAN, target_is_player),
                0
            );
            assert_eq!(
                experience_for_pet_damage(&default, f32::INFINITY, target_is_player),
                0
            );
            assert_eq!(
                experience_for_pet_damage(&default, f32::NEG_INFINITY, target_is_player),
                0
            );
        }

        let boosted = CombatExperienceConfig {
            multiplier: 2.5,
            max_damage: 20.0,
        };
        assert_eq!(experience_for_pet_damage(&boosted, 4.0, true), 10);
        assert_eq!(experience_for_pet_damage(&boosted, 4.0, false), 5);
        assert_eq!(experience_for_pet_damage(&boosted, 50.0, true), 50);
        assert_eq!(experience_for_pet_damage(&boosted, 50.0, false), 25);

        let disabled = CombatExperienceConfig {
            multiplier: 0.0,
            max_damage: 100.0,
        };
        assert_eq!(experience_for_pet_damage(&disabled, 10.0, true), 0);
        assert_eq!(experience_for_pet_damage(&disabled, 10.0, false), 0);
    }
}
