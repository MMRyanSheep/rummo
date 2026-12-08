use pumpkin_plugin_api::events::{EntityDamageEvent, EventData, EventHandler, EventPriority};
use pumpkin_plugin_api::{Context, DamageType, Result, Server};

use crate::skills::acrobatics;
use crate::skills::skill_manager::{SkillManager, SkillType};

pub(crate) fn register(context: &Context) -> Result<()> {
    context.register_event_handler(EntityDamage, EventPriority::Normal, true)?;
    Ok(())
}

struct EntityDamage;

impl EventHandler<EntityDamageEvent> for EntityDamage {
    fn handle(
        &self,
        server: Server,
        mut data: EventData<EntityDamageEvent>,
    ) -> EventData<EntityDamageEvent> {
        if data.cancelled || !data.damage.is_finite() || data.damage <= 0.0 {
            return data;
        }

        #[expect(
            clippy::single_match,
            reason = "Other damage types will be handled in additional match arms"
        )]
        match data.damage_type {
            DamageType::Fall => {
                let players = server.get_all_players();
                let Some(player) = players
                    .iter()
                    .find(|player| player.as_entity().get_id() as i32 == data.entity_id)
                else {
                    return data;
                };
                let experience = acrobatics::fall_damage_experience(data.damage);
                if experience > 0
                    && let Err(error) =
                        SkillManager::add_exp(player, SkillType::Acrobatics, experience)
                {
                    tracing::error!(
                        entity_id = data.entity_id,
                        %error,
                        "Failed to add acrobatics experience"
                    );
                }
                match SkillManager::get_skill(player, SkillType::Acrobatics) {
                    Ok(skill) => {
                        data.damage = acrobatics::reduce_fall_damage(data.damage, skill.level);
                        if data.damage <= 0.0 {
                            data.cancelled = true;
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
        data
    }
}
