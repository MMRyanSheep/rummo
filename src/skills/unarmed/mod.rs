pub(crate) mod disarm;
pub(crate) mod effects;

use crate::abilities::unarmed::berserk;
use crate::skills::combat::{self, MeleeHit};
use crate::skills::experience_for_damage;
use crate::skills::skill_manager::SkillType;

/// Awards Unarmed melee experience and applies Unarmed hit effects, returning the updated damage.
pub(crate) async fn try_melee_hit(hit: &MeleeHit<'_>) -> f32 {
    let experience = experience_for_damage(hit.damage, hit.target.is_player());
    let mut damage = hit.damage;
    if let Some(level) = combat::award_exp_and_level(hit, SkillType::Unarmed, experience) {
        damage = effects::add_bonus_damage(damage, level);
        if let Some(target) = hit.target.as_player() {
            disarm::try_disarm(target, level).await;
        }
    }
    berserk::boost_damage_for_uuid(hit.attacker_uuid, damage)
}
