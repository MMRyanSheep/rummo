use std::collections::{HashMap, HashSet};
use std::path::Path;

use pumpkin_plugin_api::events::{BlockBreakEvent, EventData, EventHandler, EventPriority};
use pumpkin_plugin_api::{Context, Result, Server};

use crate::abilities::woodcutting::tree_feller;
use crate::config;
use crate::skills::mining::placed_ore_tracker;
use crate::skills::skill_manager::{SkillManager, SkillType};

const DEFAULT_MINING_EXPERIENCE: &str = include_str!("../../config/mining_experience.toml");
const DEFAULT_WOODCUTTING_EXPERIENCE: &str =
    include_str!("../../config/woodcutting_experience.toml");

pub(crate) struct BlockBreak {
    experience: HashMap<String, (SkillType, u32)>,
}

impl BlockBreak {
    /// Loads mining and woodcutting block experience tables into one lookup map.
    pub(crate) fn load(directory: &Path) -> Result<Self> {
        let mut experience = HashMap::new();
        load_experience_file(
            &directory.join("mining_experience.toml"),
            DEFAULT_MINING_EXPERIENCE,
            SkillType::Mining,
            &mut experience,
        )?;
        load_experience_file(
            &directory.join("woodcutting_experience.toml"),
            DEFAULT_WOODCUTTING_EXPERIENCE,
            SkillType::Woodcutting,
            &mut experience,
        )?;
        Ok(Self { experience })
    }

    pub(crate) fn register(self, context: &Context) -> Result<()> {
        context.register_event_handler(self, EventPriority::Normal, false)?;
        Ok(())
    }
}

fn load_experience_file(
    path: &Path,
    default: &str,
    skill: SkillType,
    experience: &mut HashMap<String, (SkillType, u32)>,
) -> Result<()> {
    let rewards: HashMap<String, u32> = config::load(path, default)?;
    let mut seen = HashSet::with_capacity(rewards.len());
    experience.reserve(rewards.len());
    for (block, &exp) in &rewards {
        let id = placed_ore_tracker::block_id(block);
        if !seen.insert(id) {
            return Err(format!(
                "Duplicate {} experience for {id} in {}",
                skill.id(),
                path.display()
            ));
        }
        if exp == 0 {
            continue;
        }
        if let Some(&(existing_skill, _)) = experience.get(id) {
            return Err(format!(
                "Block {id} has both {} and {} experience in {}",
                existing_skill.id(),
                skill.id(),
                path.display()
            ));
        }
        experience.insert(id.to_owned(), (skill, exp));
    }
    Ok(())
}

impl EventHandler<BlockBreakEvent> for BlockBreak {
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
        if let Some(&(skill, exp)) = self.experience.get(id) {
            match skill {
                SkillType::Woodcutting => {
                    if let Err(error) = SkillManager::add_exp(player, SkillType::Woodcutting, exp) {
                        tracing::error!(
                            block = %data.block,
                            %error,
                            "Failed to add woodcutting experience"
                        );
                    }
                }
                SkillType::Mining => {
                    if placed_ore_tracker::can_gain_experience(player, id, data.block_pos)
                        && let Err(error) = SkillManager::add_exp(player, SkillType::Mining, exp)
                    {
                        tracing::error!(
                            block = %data.block,
                            %error,
                            "Failed to add mining experience"
                        );
                    }
                }
                _ => {}
            }
        }
        tree_feller::try_fell_tree(player, id, data.block_pos, data.should_drop);
        data
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;

    fn temp_dir(label: &str) -> PathBuf {
        let timestamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
        let directory = std::env::temp_dir().join(format!(
            "rummo-block-break-{label}-{}-{}",
            std::process::id(),
            timestamp.as_nanos()
        ));
        fs::create_dir_all(&directory).unwrap();
        directory
    }

    #[test]
    fn loads_default_mining_and_woodcutting_experience_tables() {
        let directory = temp_dir("defaults");
        let handler = BlockBreak::load(&directory).unwrap();

        let expected_woodcutting = [
            ("oak_log", 70),
            ("stripped_oak_log", 70),
            ("oak_wood", 70),
            ("stripped_oak_wood", 70),
            ("spruce_log", 80),
            ("stripped_spruce_log", 80),
            ("spruce_wood", 70),
            ("stripped_spruce_wood", 80),
            ("birch_log", 90),
            ("stripped_birch_log", 90),
            ("birch_wood", 70),
            ("stripped_birch_wood", 90),
            ("jungle_log", 100),
            ("stripped_jungle_log", 100),
            ("jungle_wood", 70),
            ("stripped_jungle_wood", 100),
            ("acacia_log", 90),
            ("stripped_acacia_log", 90),
            ("acacia_wood", 70),
            ("stripped_acacia_wood", 90),
            ("dark_oak_log", 90),
            ("stripped_dark_oak_log", 90),
            ("dark_oak_wood", 70),
            ("stripped_dark_oak_wood", 90),
            ("cherry_log", 105),
            ("stripped_cherry_log", 105),
            ("cherry_wood", 105),
            ("stripped_cherry_wood", 70),
            ("mangrove_log", 95),
            ("stripped_mangrove_log", 110),
            ("mangrove_wood", 80),
            ("stripped_mangrove_wood", 100),
            ("pale_oak_log", 130),
            ("stripped_pale_oak_log", 130),
            ("pale_oak_wood", 110),
            ("stripped_pale_oak_wood", 90),
            ("crimson_stem", 35),
            ("stripped_crimson_stem", 50),
            ("crimson_hyphae", 50),
            ("stripped_crimson_hyphae", 50),
            ("warped_stem", 35),
            ("stripped_warped_stem", 50),
            ("warped_hyphae", 50),
            ("stripped_warped_hyphae", 50),
            ("shroomlight", 100),
            ("mushroom_stem", 80),
            ("red_mushroom_block", 70),
            ("brown_mushroom_block", 70),
            ("mangrove_roots", 10),
            ("nether_wart_block", 1),
            ("warped_wart_block", 1),
        ];

        for (block, exp) in expected_woodcutting {
            assert_eq!(
                handler.experience.get(block),
                Some(&(SkillType::Woodcutting, exp)),
                "{block}"
            );
        }
        assert_eq!(
            handler.experience.get("diamond_ore"),
            Some(&(SkillType::Mining, 2400))
        );
        assert_eq!(
            handler.experience.get("stone"),
            Some(&(SkillType::Mining, 15))
        );
        assert_eq!(handler.experience.get("dirt"), None);

        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn skips_zero_entries_and_allows_moving_block_between_skills() {
        let directory = temp_dir("zero-move");
        fs::write(
            directory.join("mining_experience.toml"),
            "stone = 0\nobsidian = 150\n",
        )
        .unwrap();
        fs::write(
            directory.join("woodcutting_experience.toml"),
            "stone = 25\noak_log = 0\n",
        )
        .unwrap();

        let handler = BlockBreak::load(&directory).unwrap();
        assert_eq!(
            handler.experience.get("stone"),
            Some(&(SkillType::Woodcutting, 25))
        );
        assert_eq!(
            handler.experience.get("obsidian"),
            Some(&(SkillType::Mining, 150))
        );
        assert_eq!(handler.experience.get("oak_log"), None);

        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn rejects_duplicate_keys_within_a_file_and_conflicts_across_files() {
        let duplicate_dir = temp_dir("duplicate");
        fs::write(duplicate_dir.join("mining_experience.toml"), "").unwrap();
        fs::write(
            duplicate_dir.join("woodcutting_experience.toml"),
            "oak_log = 70\n\"minecraft:oak_log\" = 80\n",
        )
        .unwrap();
        let error = BlockBreak::load(&duplicate_dir).err().unwrap();
        assert!(
            error.contains("Duplicate woodcutting experience"),
            "{error}"
        );
        assert!(error.contains("woodcutting_experience.toml"), "{error}");
        fs::remove_dir_all(duplicate_dir).unwrap();

        let conflict_dir = temp_dir("conflict");
        fs::write(
            conflict_dir.join("mining_experience.toml"),
            "oak_log = 10\n",
        )
        .unwrap();
        fs::write(
            conflict_dir.join("woodcutting_experience.toml"),
            "oak_log = 70\n",
        )
        .unwrap();
        let error = BlockBreak::load(&conflict_dir).err().unwrap();
        assert!(error.contains("mining and woodcutting"), "{error}");
        assert!(error.contains("woodcutting_experience.toml"), "{error}");
        fs::remove_dir_all(conflict_dir).unwrap();
    }
}
