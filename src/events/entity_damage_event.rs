use pumpkin_plugin_api::events::{EntityDamageEvent, EventHandler, EventPriority, EventRef};
use pumpkin_plugin_api::{Context, DamageType, Server};

use super::player_index;
use crate::skills::acrobatics;
use crate::skills::skill_manager::{SkillManager, SkillType};

pub(crate) fn register(context: &Context) {
    context.register_event_handler(EntityDamage, EventPriority::Normal, true);
}

struct EntityDamage;

impl EventHandler<EntityDamageEvent> for EntityDamage {
    async fn handle(&self, server: Server, event: EventRef<'_, EntityDamageEvent>) {
        let Ok(mut data) = event.get() else {
            return;
        };
        if data.cancelled
            || !data.damage.is_finite()
            || data.damage <= 0.0
            || (data.damage_type != DamageType::Fall && !acrobatics::is_dodgeable(data.damage_type))
        {
            return;
        }

        let Some(player) = player_index::get_player(&server, data.entity_id) else {
            return;
        };

        let mut modified = false;
        match data.damage_type {
            DamageType::Fall => {
                let experience = acrobatics::fall_damage_experience(data.damage);
                if experience > 0
                    && let Err(error) =
                        SkillManager::add_exp(&player, SkillType::Acrobatics, experience)
                {
                    tracing::error!(
                        entity_id = data.entity_id,
                        %error,
                        "Failed to add acrobatics experience"
                    );
                }
                match SkillManager::get_skill(&player, SkillType::Acrobatics) {
                    Ok(skill) => {
                        let reduced = acrobatics::reduce_fall_damage(data.damage, skill.level);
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
            }
            damage_type if acrobatics::is_dodgeable(damage_type) => {
                match SkillManager::get_skill(&player, SkillType::Acrobatics) {
                    Ok(skill) => {
                        if acrobatics::should_dodge(skill.level) {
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
            _ => {}
        }

        if modified && let Err(error) = event.set(data) {
            tracing::error!(%error, "Failed to apply entity damage event changes");
        }
    }
}
