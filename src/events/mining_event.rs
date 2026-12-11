use std::collections::HashMap;
use std::path::Path;

use pumpkin_plugin_api::events::{BlockBreakEvent, EventData, EventHandler, EventPriority};
use pumpkin_plugin_api::{Context, Result, Server};

use crate::config;
use crate::skills::mining::placed_ore_tracker;
use crate::skills::skill_manager::{SkillManager, SkillType};

const DEFAULT_EXPERIENCE: &str = include_str!("../../config/mining_experience.toml");

pub(crate) struct MiningEvent {
    experience: HashMap<String, u32>,
}

impl MiningEvent {
    pub(crate) fn load(context: &Context) -> Result<Self> {
        let path = Path::new(&context.get_data_folder()).join("mining_experience.toml");
        let rewards: HashMap<String, u32> = config::load(&path, DEFAULT_EXPERIENCE)?;
        let mut experience = HashMap::with_capacity(rewards.len());
        for (block, exp) in rewards {
            let id = placed_ore_tracker::block_id(&block);
            if experience.insert(id.to_owned(), exp).is_some() {
                return Err(format!(
                    "Duplicate mining experience for {id} in {}",
                    path.display()
                ));
            }
        }
        Ok(Self { experience })
    }

    pub(crate) fn register(self, context: &Context) -> Result<()> {
        context.register_event_handler(self, EventPriority::Normal, false)?;
        Ok(())
    }
}

impl EventHandler<BlockBreakEvent> for MiningEvent {
    fn handle(
        &self,
        _server: Server,
        data: EventData<BlockBreakEvent>,
    ) -> EventData<BlockBreakEvent> {
        if data.cancelled {
            return data;
        }
        let Some(player) = data.player.as_ref() else {
            return data;
        };
        let id = placed_ore_tracker::block_id(&data.block);
        let Some(&exp) = self.experience.get(id) else {
            return data;
        };

        if exp > 0
            && placed_ore_tracker::can_gain_experience(player, id, data.block_pos)
            && let Err(error) = SkillManager::add_exp(player, SkillType::Mining, exp)
        {
            tracing::error!(block = %data.block, %error, "Failed to add mining experience");
        }
        return data;
    }
}
