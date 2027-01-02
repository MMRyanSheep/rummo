use std::collections::{HashMap, HashSet};
use std::path::Path;

use pumpkin_plugin_api::Result;

use crate::config;
use crate::fast_hash::FxHashMap;
use crate::keys::RegistryKey;
use crate::skills::skill_manager::SkillType;

const DEFAULT_MINING_EXPERIENCE: &str = include_str!("../../config/mining_experience.toml");
const DEFAULT_WOODCUTTING_EXPERIENCE: &str =
    include_str!("../../config/woodcutting_experience.toml");
const DEFAULT_HERBALISM_EXPERIENCE: &str = include_str!("../../config/herbalism_experience.toml");
const DEFAULT_EXCAVATION_EXPERIENCE: &str = include_str!("../../config/excavation_experience.toml");

/// Merged per-block experience lookup loaded from the gathering skill experience configs.
pub(crate) struct BlockExperienceConfig {
    entries: FxHashMap<String, (SkillType, u32)>,
}

impl BlockExperienceConfig {
    /// Loads mining, woodcutting, herbalism, and excavation block experience tables into one lookup map.
    pub(crate) fn load(directory: &Path) -> Result<Self> {
        let mining_path = directory.join("mining_experience.toml");
        let woodcutting_path = directory.join("woodcutting_experience.toml");
        let herbalism_path = directory.join("herbalism_experience.toml");
        let excavation_path = directory.join("excavation_experience.toml");
        let mining =
            load_experience_file(&mining_path, DEFAULT_MINING_EXPERIENCE, SkillType::Mining)?;
        let woodcutting = load_experience_file(
            &woodcutting_path,
            DEFAULT_WOODCUTTING_EXPERIENCE,
            SkillType::Woodcutting,
        )?;
        let herbalism = load_experience_file(
            &herbalism_path,
            DEFAULT_HERBALISM_EXPERIENCE,
            SkillType::Herbalism,
        )?;
        let excavation = load_experience_file(
            &excavation_path,
            DEFAULT_EXCAVATION_EXPERIENCE,
            SkillType::Excavation,
        )?;
        match merge_experience_tables([
            (SkillType::Mining, mining),
            (SkillType::Woodcutting, woodcutting),
            (SkillType::Herbalism, herbalism),
            (SkillType::Excavation, excavation),
        ]) {
            Ok(entries) => Ok(Self { entries }),
            Err(error) => {
                tracing::error!(
                    mining = %mining_path.display(),
                    woodcutting = %woodcutting_path.display(),
                    herbalism = %herbalism_path.display(),
                    excavation = %excavation_path.display(),
                    %error,
                    "Conflicting experience configs, overwriting with defaults"
                );
                let mining = parse_default_experience(
                    &mining_path,
                    DEFAULT_MINING_EXPERIENCE,
                    SkillType::Mining,
                )?;
                let woodcutting = parse_default_experience(
                    &woodcutting_path,
                    DEFAULT_WOODCUTTING_EXPERIENCE,
                    SkillType::Woodcutting,
                )?;
                let herbalism = parse_default_experience(
                    &herbalism_path,
                    DEFAULT_HERBALISM_EXPERIENCE,
                    SkillType::Herbalism,
                )?;
                let excavation = parse_default_experience(
                    &excavation_path,
                    DEFAULT_EXCAVATION_EXPERIENCE,
                    SkillType::Excavation,
                )?;
                let entries = merge_experience_tables([
                    (SkillType::Mining, mining),
                    (SkillType::Woodcutting, woodcutting),
                    (SkillType::Herbalism, herbalism),
                    (SkillType::Excavation, excavation),
                ])?;
                config::write_default(&mining_path, DEFAULT_MINING_EXPERIENCE)?;
                config::write_default(&woodcutting_path, DEFAULT_WOODCUTTING_EXPERIENCE)?;
                config::write_default(&herbalism_path, DEFAULT_HERBALISM_EXPERIENCE)?;
                config::write_default(&excavation_path, DEFAULT_EXCAVATION_EXPERIENCE)?;
                Ok(Self { entries })
            }
        }
    }

    pub(crate) fn get<'a>(&self, block_id: impl Into<RegistryKey<'a>>) -> Option<(SkillType, u32)> {
        self.entries.get(block_id.into().normalized()).copied()
    }

    pub(crate) fn iter_herbalism(&self) -> impl Iterator<Item = (&str, u32)> {
        self.entries.iter().filter_map(|(id, &(skill, exp))| {
            (skill == SkillType::Herbalism).then_some((id.as_str(), exp))
        })
    }

    pub(crate) fn iter_excavation(&self) -> impl Iterator<Item = (&str, u32)> {
        self.entries.iter().filter_map(|(id, &(skill, exp))| {
            (skill == SkillType::Excavation).then_some((id.as_str(), exp))
        })
    }
}

fn load_experience_file(
    path: &Path,
    default: &str,
    skill: SkillType,
) -> Result<HashMap<String, u32>> {
    config::load(path, default, |rewards: HashMap<String, u32>| {
        validate_experience_entries(rewards, skill)
    })
}

fn parse_default_experience(
    path: &Path,
    default: &str,
    skill: SkillType,
) -> Result<HashMap<String, u32>> {
    let rewards: HashMap<String, u32> = toml::from_str(default)
        .map_err(|error| format!("Cannot load default {}: {error}", path.display()))?;
    validate_experience_entries(rewards, skill)
        .map_err(|error| format!("Cannot load default {}: {error}", path.display()))
}

fn validate_experience_entries(
    rewards: HashMap<String, u32>,
    skill: SkillType,
) -> Result<HashMap<String, u32>> {
    let mut entries = HashMap::with_capacity(rewards.len());
    let mut seen = HashSet::with_capacity(rewards.len());
    for (block, exp) in rewards {
        let id = RegistryKey::new(&block).normalized();
        if !seen.insert(id.to_owned()) {
            return Err(format!("Duplicate {} experience for {id}", skill.id()));
        }
        if exp != 0 {
            entries.insert(id.to_owned(), exp);
        }
    }
    Ok(entries)
}

fn merge_experience_tables<const N: usize>(
    tables: [(SkillType, HashMap<String, u32>); N],
) -> Result<FxHashMap<String, (SkillType, u32)>> {
    let capacity = tables.iter().map(|(_, entries)| entries.len()).sum();
    let mut experience: FxHashMap<String, (SkillType, u32)> =
        FxHashMap::with_capacity_and_hasher(capacity, Default::default());
    for (skill, entries) in tables {
        for (id, exp) in entries {
            if let Some(&(existing_skill, _)) = experience.get(&id) {
                return Err(format!(
                    "Block {id} has both {} and {} experience",
                    existing_skill.id(),
                    skill.id()
                ));
            }
            experience.insert(id, (skill, exp));
        }
    }
    Ok(experience)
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
            "rummo-block-experience-{label}-{}-{}",
            std::process::id(),
            timestamp.as_nanos()
        ));
        fs::create_dir_all(&directory).unwrap();
        directory
    }

    #[test]
    fn loads_default_mining_woodcutting_and_herbalism_experience_tables() {
        let directory = temp_dir("defaults");
        let config = BlockExperienceConfig::load(&directory).unwrap();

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
            ("mushroom_stem", 80),
            ("red_mushroom_block", 70),
            ("brown_mushroom_block", 70),
            ("mangrove_roots", 10),
        ];

        for (block, exp) in expected_woodcutting {
            assert_eq!(
                config.get(block),
                Some((SkillType::Woodcutting, exp)),
                "{block}"
            );
            assert_eq!(
                config.get(&format!("minecraft:{block}")),
                Some((SkillType::Woodcutting, exp)),
                "minecraft:{block}"
            );
        }

        let expected_herbalism = [
            ("torchflower", 90),
            ("beetroots", 50),
            ("carrots", 50),
            ("nether_wart", 50),
            ("potatoes", 50),
            ("sweet_berry_bush", 50),
            ("wheat", 50),
            ("cocoa", 30),
            ("sugar_cane", 30),
            ("melon", 20),
            ("pumpkin", 20),
            ("wither_rose", 500),
            ("allium", 300),
            ("azure_bluet", 150),
            ("blue_orchid", 150),
            ("cornflower", 150),
            ("golden_dandelion", 150),
            ("lily_of_the_valley", 150),
            ("orange_tulip", 150),
            ("oxeye_daisy", 150),
            ("pink_tulip", 150),
            ("red_tulip", 150),
            ("white_tulip", 150),
            ("dandelion", 100),
            ("poppy", 100),
            ("open_eyeblossom", 66),
            ("closed_eyeblossom", 66),
            ("cactus_flower", 60),
            ("lilac", 50),
            ("peony", 50),
            ("rose_bush", 50),
            ("sunflower", 50),
            ("large_fern", 50),
            ("tall_grass", 50),
            ("cactus", 30),
            ("dead_bush", 30),
            ("firefly_bush", 15),
            ("wildflowers", 15),
            ("bush", 11),
            ("pink_petals", 10),
            ("tall_dry_grass", 12),
            ("fern", 10),
            ("short_grass", 10),
            ("vine", 10),
            ("bamboo", 10),
            ("weeping_vines_plant", 10),
            ("twisting_vines_plant", 10),
            ("short_dry_grass", 6),
            ("leaf_litter", 2),
            ("glow_lichen", 1),
            ("pitcher_plant", 160),
            ("moss_block", 150),
            ("pale_hanging_moss", 150),
            ("big_dripleaf", 140),
            ("small_dripleaf", 140),
            ("cave_vines", 90),
            ("cave_vines_plant", 90),
            ("pale_moss_block", 10),
            ("pale_moss_carpet", 10),
            ("brown_mushroom", 150),
            ("red_mushroom", 150),
            ("crimson_fungus", 50),
            ("warped_fungus", 50),
            ("shroomlight", 250),
            ("nether_sprouts", 10),
            ("crimson_roots", 6),
            ("warped_roots", 6),
            ("nether_wart_block", 3),
            ("warped_wart_block", 3),
            ("horn_coral", 175),
            ("horn_coral_fan", 175),
            ("horn_coral_wall_fan", 175),
            ("fire_coral", 120),
            ("fire_coral_fan", 120),
            ("fire_coral_wall_fan", 120),
            ("brain_coral", 90),
            ("brain_coral_fan", 90),
            ("brain_coral_wall_fan", 90),
            ("tube_coral", 80),
            ("tube_coral_fan", 80),
            ("tube_coral_wall_fan", 80),
            ("bubble_coral", 75),
            ("bubble_coral_fan", 75),
            ("bubble_coral_wall_fan", 75),
            ("dead_horn_coral", 10),
            ("dead_horn_coral_fan", 10),
            ("dead_horn_coral_wall_fan", 10),
            ("dead_fire_coral", 10),
            ("dead_fire_coral_fan", 10),
            ("dead_fire_coral_wall_fan", 10),
            ("dead_brain_coral", 10),
            ("dead_brain_coral_fan", 10),
            ("dead_brain_coral_wall_fan", 10),
            ("dead_tube_coral", 10),
            ("dead_tube_coral_fan", 10),
            ("dead_tube_coral_wall_fan", 10),
            ("dead_bubble_coral", 10),
            ("dead_bubble_coral_fan", 10),
            ("dead_bubble_coral_wall_fan", 10),
            ("lily_pad", 100),
            ("seagrass", 10),
            ("tall_seagrass", 10),
            ("kelp", 3),
            ("kelp_plant", 3),
            ("bee_nest", 200),
            ("chorus_flower", 25),
            ("chorus_plant", 1),
        ];

        for (block, exp) in expected_herbalism {
            assert_eq!(
                config.get(block),
                Some((SkillType::Herbalism, exp)),
                "{block}"
            );
        }
        assert_eq!(config.get("diamond_ore"), Some((SkillType::Mining, 2400)));
        assert_eq!(config.get("stone"), Some((SkillType::Mining, 15)));

        let expected_excavation = [
            ("muddy_mangrove_roots", 90),
            ("mud", 80),
            ("rooted_dirt", 60),
            ("clay", 40),
            ("coarse_dirt", 40),
            ("dirt", 40),
            ("grass_block", 40),
            ("gravel", 40),
            ("mycelium", 40),
            ("podzol", 40),
            ("red_sand", 40),
            ("sand", 40),
            ("snow_block", 40),
            ("soul_sand", 40),
            ("soul_soil", 40),
            ("snow", 20),
        ];
        for (block, exp) in expected_excavation {
            assert_eq!(
                config.get(block),
                Some((SkillType::Excavation, exp)),
                "{block}"
            );
        }
        assert_eq!(config.get("oak_planks"), None);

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
        fs::write(
            directory.join("herbalism_experience.toml"),
            "oak_log = 40\nwheat = 0\n",
        )
        .unwrap();
        fs::write(
            directory.join("excavation_experience.toml"),
            "wheat = 30\ndirt = 0\n",
        )
        .unwrap();

        let config = BlockExperienceConfig::load(&directory).unwrap();
        assert_eq!(config.get("stone"), Some((SkillType::Woodcutting, 25)));
        assert_eq!(config.get("obsidian"), Some((SkillType::Mining, 150)));
        assert_eq!(config.get("oak_log"), Some((SkillType::Herbalism, 40)));
        assert_eq!(config.get("wheat"), Some((SkillType::Excavation, 30)));
        assert_eq!(config.get("dirt"), None);

        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn overwrites_duplicate_and_conflicting_experience_files_with_defaults() {
        let duplicate_dir = temp_dir("duplicate");
        let mining_path = duplicate_dir.join("mining_experience.toml");
        let woodcutting_path = duplicate_dir.join("woodcutting_experience.toml");
        let herbalism_path = duplicate_dir.join("herbalism_experience.toml");
        let excavation_path = duplicate_dir.join("excavation_experience.toml");
        fs::write(&mining_path, "").unwrap();
        fs::write(
            &woodcutting_path,
            "oak_log = 70\n\"minecraft:oak_log\" = 80\n",
        )
        .unwrap();
        fs::write(&herbalism_path, "").unwrap();
        fs::write(&excavation_path, "").unwrap();
        let config = BlockExperienceConfig::load(&duplicate_dir).unwrap();
        assert_eq!(config.get("oak_log"), Some((SkillType::Woodcutting, 70)));
        assert_eq!(config.get("stone"), None);
        assert_eq!(config.get("wheat"), None);
        assert_eq!(config.get("dirt"), None);
        assert_eq!(fs::read_to_string(&mining_path).unwrap(), "");
        assert_eq!(
            fs::read_to_string(&woodcutting_path).unwrap(),
            DEFAULT_WOODCUTTING_EXPERIENCE
        );
        assert_eq!(fs::read_to_string(&herbalism_path).unwrap(), "");
        assert_eq!(fs::read_to_string(&excavation_path).unwrap(), "");
        fs::remove_dir_all(duplicate_dir).unwrap();

        let conflict_dir = temp_dir("conflict");
        let mining_path = conflict_dir.join("mining_experience.toml");
        let woodcutting_path = conflict_dir.join("woodcutting_experience.toml");
        let herbalism_path = conflict_dir.join("herbalism_experience.toml");
        let excavation_path = conflict_dir.join("excavation_experience.toml");
        fs::write(&mining_path, "oak_log = 10\n").unwrap();
        fs::write(&woodcutting_path, "oak_log = 70\n").unwrap();
        fs::write(&herbalism_path, "wheat = 100\n").unwrap();
        fs::write(&excavation_path, "dirt = 10\n").unwrap();
        let config = BlockExperienceConfig::load(&conflict_dir).unwrap();
        assert_eq!(config.get("oak_log"), Some((SkillType::Woodcutting, 70)));
        assert_eq!(config.get("stone"), Some((SkillType::Mining, 15)));
        assert_eq!(config.get("wheat"), Some((SkillType::Herbalism, 50)));
        assert_eq!(config.get("dirt"), Some((SkillType::Excavation, 40)));
        assert_eq!(
            fs::read_to_string(&mining_path).unwrap(),
            DEFAULT_MINING_EXPERIENCE
        );
        assert_eq!(
            fs::read_to_string(&woodcutting_path).unwrap(),
            DEFAULT_WOODCUTTING_EXPERIENCE
        );
        assert_eq!(
            fs::read_to_string(&herbalism_path).unwrap(),
            DEFAULT_HERBALISM_EXPERIENCE
        );
        assert_eq!(
            fs::read_to_string(&excavation_path).unwrap(),
            DEFAULT_EXCAVATION_EXPERIENCE
        );
        assert_eq!(
            fs::read_to_string(mining_path.with_added_extension("bak")).unwrap(),
            "oak_log = 10\n"
        );
        assert_eq!(
            fs::read_to_string(woodcutting_path.with_added_extension("bak")).unwrap(),
            "oak_log = 70\n"
        );
        assert_eq!(
            fs::read_to_string(herbalism_path.with_added_extension("bak")).unwrap(),
            "wheat = 100\n"
        );
        assert_eq!(
            fs::read_to_string(excavation_path.with_added_extension("bak")).unwrap(),
            "dirt = 10\n"
        );
        fs::remove_dir_all(conflict_dir).unwrap();
    }

    #[test]
    #[ignore]
    #[allow(clippy::print_stdout)]
    fn bench_300ccu_block_experience_lookup() {
        use std::hint::black_box;
        use std::time::Instant;

        let directory = temp_dir("bench-300ccu");
        let config = BlockExperienceConfig::load(&directory).unwrap();
        let blocks = [
            "stone",
            "deepslate",
            "diamond_ore",
            "oak_log",
            "birch_log",
            "wheat",
            "sugar_cane",
            "short_grass",
            "dirt",
            "gravel",
            "sand",
            "mud",
            "cobblestone",
            "oak_planks",
            "air",
            "bedrock",
        ];

        let start = Instant::now();
        let mut total_exp = 0u64;
        for i in 0usize..200_000 {
            if let Some((_, exp)) = config.get(blocks[i % blocks.len()]) {
                total_exp = total_exp.wrapping_add(u64::from(exp));
            }
        }
        black_box(total_exp);
        let elapsed = start.elapsed();

        println!(
            "[BENCH] block_experience_4skills_200k_get: {:?} (entries={})",
            elapsed,
            config.entries.len()
        );
        fs::remove_dir_all(directory).unwrap();
    }
}
