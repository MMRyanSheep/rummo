pub(crate) mod config;
pub(crate) mod double_drops;
pub(crate) mod green_thumb;
pub(crate) mod hylian_luck;
pub(crate) mod shroom_thumb;

use std::sync::OnceLock;

use pumpkin_plugin_api::{Block, Result};

use crate::skills::block_experience::BlockExperienceConfig;

const AGEABLE_CROPS: &[&str] = &[
    "wheat",
    "carrots",
    "potatoes",
    "beetroots",
    "nether_wart",
    "cocoa",
    "sweet_berry_bush",
];

static MATURE_CROP_STATES: OnceLock<MatureCropTable> = OnceLock::new();

struct MatureCropTable {
    words: Box<[u64]>,
}

impl MatureCropTable {
    fn from_state_ids(state_count: usize, state_ids: impl IntoIterator<Item = u16>) -> Self {
        let mut words = vec![0u64; state_count.div_ceil(u64::BITS as usize)];
        for state_id in state_ids {
            let index = usize::from(state_id);
            if index < state_count {
                words[index >> 6] |= 1u64 << (index & 63);
            }
        }
        Self {
            words: words.into_boxed_slice(),
        }
    }

    fn build() -> Result<Self> {
        let state_count = Block::total_state_count() as usize;
        let mut mature = Vec::new();
        for &crop in AGEABLE_CROPS {
            let key = format!("minecraft:{crop}");
            let Some(block) = Block::from_name(&key) else {
                continue;
            };
            for state in block.get_states() {
                if is_harvestable(crop, &state.get_properties()) {
                    mature.push(state.id);
                }
            }
        }
        Ok(Self::from_state_ids(state_count, mature))
    }

    #[inline]
    fn contains(&self, state_id: u16) -> bool {
        let index = usize::from(state_id);
        self.words
            .get(index >> 6)
            .is_some_and(|word| (word & (1u64 << (index & 63))) != 0)
    }
}

/// Precomputes Herbalism block-state lookup tables for O(1) harvest, drop, replant, and conversion checks.
pub(crate) fn initialize(experience: &BlockExperienceConfig) -> Result<()> {
    let table = MatureCropTable::build()?;
    let _ = MATURE_CROP_STATES.set(table);
    double_drops::initialize(experience)?;
    green_thumb::initialize()?;
    Ok(())
}

/// Clears runtime Herbalism task state on plugin unload.
pub(crate) fn clear() {
    green_thumb::clear();
}

/// Reports whether `state_id` belongs to a mature ageable crop.
#[inline]
pub(crate) fn is_mature_crop_state_id(state_id: u16) -> Option<bool> {
    MATURE_CROP_STATES
        .get()
        .map(|table| table.contains(state_id))
}

/// Minimum `age` block-state property required before a crop awards Herbalism experience.
pub(crate) fn minimum_harvest_age(block_id: &str) -> Option<u8> {
    match block_id {
        "wheat" | "carrots" | "potatoes" => Some(7),
        "beetroots" | "nether_wart" => Some(3),
        "cocoa" | "sweet_berry_bush" => Some(2),
        _ => None,
    }
}

/// Reports whether a block with the given state properties is mature enough to award Herbalism XP.
pub(crate) fn is_harvestable(block_id: &str, properties: &[(String, String)]) -> bool {
    let Some(min_age) = minimum_harvest_age(block_id) else {
        return true;
    };
    properties
        .iter()
        .any(|(key, value)| key == "age" && value.parse::<u8>().is_ok_and(|age| age >= min_age))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn age_props(age: &str) -> Vec<(String, String)> {
        vec![("age".to_owned(), age.to_owned())]
    }

    #[test]
    fn requires_mature_age_for_crops_and_berries() {
        for crop in ["wheat", "carrots", "potatoes"] {
            assert_eq!(minimum_harvest_age(crop), Some(7), "{crop}");
            assert!(!is_harvestable(crop, &age_props("0")), "{crop}");
            assert!(!is_harvestable(crop, &age_props("6")), "{crop}");
            assert!(is_harvestable(crop, &age_props("7")), "{crop}");
            assert!(!is_harvestable(crop, &[]), "{crop}");
        }

        for crop in ["beetroots", "nether_wart"] {
            assert_eq!(minimum_harvest_age(crop), Some(3), "{crop}");
            assert!(!is_harvestable(crop, &age_props("2")), "{crop}");
            assert!(is_harvestable(crop, &age_props("3")), "{crop}");
        }

        assert_eq!(minimum_harvest_age("cocoa"), Some(2));
        assert!(!is_harvestable("cocoa", &age_props("1")));
        assert!(is_harvestable(
            "cocoa",
            &[
                ("facing".to_owned(), "north".to_owned()),
                ("age".to_owned(), "2".to_owned()),
            ]
        ));

        assert_eq!(minimum_harvest_age("sweet_berry_bush"), Some(2));
        assert!(!is_harvestable("sweet_berry_bush", &age_props("0")));
        assert!(!is_harvestable("sweet_berry_bush", &age_props("1")));
        assert!(is_harvestable("sweet_berry_bush", &age_props("2")));
        assert!(is_harvestable("sweet_berry_bush", &age_props("3")));
    }

    #[test]
    fn treats_non_ageable_herbalism_blocks_as_harvestable() {
        for block in [
            "torchflower",
            "sugar_cane",
            "cactus",
            "dandelion",
            "shroomlight",
            "horn_coral",
            "bee_nest",
            "kelp",
        ] {
            assert_eq!(minimum_harvest_age(block), None, "{block}");
            assert!(is_harvestable(block, &[]), "{block}");
            assert!(is_harvestable(block, &age_props("0")), "{block}");
        }
    }

    #[test]
    #[ignore]
    #[allow(clippy::print_stdout)]
    fn bench_300ccu_herbalism_hot_paths() {
        use std::hint::black_box;
        use std::time::Instant;

        let mature_states: Vec<u16> = (0u16..32).map(|i| 1000 + i * 11).collect();
        let mature_table = MatureCropTable::from_state_ids(28_000, mature_states.iter().copied());
        let hylian_config = config::HylianLuckConfig::default();
        let shroom_config = config::ShroomThumbConfig::default();

        let t_mature = Instant::now();
        let mut mature_hits = 0usize;
        for i in 0u32..200_000 {
            let state_id = if i % 4 == 0 {
                mature_states[(i as usize) % mature_states.len()]
            } else {
                ((i * 17) % 28_000) as u16
            };
            if mature_table.contains(state_id) {
                mature_hits += 1;
            }
        }
        black_box(mature_hits);
        let mature_elapsed = t_mature.elapsed();

        let break_blocks = [
            "stone",
            "deepslate",
            "dirt",
            "short_grass",
            "poppy",
            "oak_log",
            "wheat",
            "potted_poppy",
            "fern",
            "dandelion",
        ];
        let t_hylian = Instant::now();
        let mut hylian_drops = 0usize;
        for i in 0u32..100_000 {
            let block = break_blocks[(i as usize) % break_blocks.len()];
            if hylian_luck::matches_enabled_block(&hylian_config, block)
                && hylian_luck::roll_bonus_drop(&hylian_config, block, (i % 100) + 1).is_some()
            {
                hylian_drops += 1;
            }
        }
        black_box(hylian_drops);
        let hylian_elapsed = t_hylian.elapsed();

        let soil_blocks = [
            "minecraft:dirt",
            "minecraft:grass_block",
            "minecraft:coarse_dirt",
            "minecraft:stone",
            "minecraft:mycelium",
        ];
        let t_shroom = Instant::now();
        let mut shroom_sum = 0.0f64;
        for i in 0u32..50_000 {
            let block = soil_blocks[(i as usize) % soil_blocks.len()];
            if shroom_thumb::is_convertible_block(block) {
                shroom_sum += shroom_thumb::chance(&shroom_config, (i % 100) + 1);
            }
        }
        black_box(shroom_sum);
        let shroom_elapsed = t_shroom.elapsed();

        println!(
            "[BENCH] herbalism_hot_300ccu: 200k_mature_bitset={:?}, 100k_hylian_luck={:?}, 50k_shroom_thumb={:?}",
            mature_elapsed, hylian_elapsed, shroom_elapsed
        );
    }
}
