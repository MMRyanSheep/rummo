use pumpkin_plugin_api::events::{EntityDamageEvent, EventHandler, EventPriority, EventRef};
use pumpkin_plugin_api::{Context, DamageType, Server};

use super::player_index;
use crate::skills::acrobatics;
use crate::skills::skill_manager::{SkillManager, SkillType};

pub(crate) fn register(context: &Context) {
    // Run after protection/god-mode plugins cancel damage so fall XP and dodge never fire on cancelled hits.
    context.register_event_handler(EntityDamage, EventPriority::Highest, true);
}

struct EntityDamage;

impl EventHandler<EntityDamageEvent> for EntityDamage {
    async fn handle(&self, server: Server, event: EventRef<'_, EntityDamageEvent>) {
        let Ok(mut data) = event.get() else {
            return;
        };
        if data.cancelled || !data.damage.is_finite() || data.damage <= 0.0 {
            return;
        }
        let is_fall = data.damage_type == DamageType::Fall;
        if !is_fall && !acrobatics::is_dodgeable(data.damage_type) {
            return;
        }

        let Some((player, uuid)) = player_index::get_player_with_uuid(&server, data.entity_id)
        else {
            return;
        };

        let mut modified = false;
        if is_fall {
            let experience = acrobatics::fall_damage_experience(data.damage);
            let updated_level = if experience > 0 {
                match SkillManager::add_exp_with_uuid(
                    &player,
                    uuid,
                    SkillType::Acrobatics,
                    experience,
                ) {
                    Ok(info) => Some(info.level),
                    Err(error) => {
                        tracing::error!(
                            entity_id = data.entity_id,
                            %error,
                            "Failed to add acrobatics experience"
                        );
                        None
                    }
                }
            } else {
                None
            };
            let level = match updated_level {
                Some(level) => Ok(level),
                None => SkillManager::get_level_by_uuid(uuid, SkillType::Acrobatics),
            };
            match level {
                Ok(level) => {
                    let reduced = acrobatics::reduce_fall_damage(data.damage, level);
                    if reduced <= 0.0 {
                        data.cancelled = true;
                        modified = true;
                    } else if reduced != data.damage {
                        data.damage = reduced;
                        modified = true;
                    }
                }
                Err(error) => {
                    tracing::error!(
                        entity_id = data.entity_id,
                        %error,
                        "Failed to read acrobatics level"
                    );
                }
            }
        } else {
            match SkillManager::get_level_by_uuid(uuid, SkillType::Acrobatics) {
                Ok(level) => {
                    if acrobatics::should_dodge(level) {
                        data.cancelled = true;
                        modified = true;
                    }
                }
                Err(error) => {
                    tracing::error!(
                        entity_id = data.entity_id,
                        %error,
                        "Failed to read acrobatics level"
                    );
                }
            }
        }

        if modified && let Err(error) = event.set(data) {
            tracing::error!(%error, "Failed to apply entity damage event changes");
        }
    }
}
