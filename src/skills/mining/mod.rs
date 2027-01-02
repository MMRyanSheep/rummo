pub(crate) mod drop_multiplier_service;
mod effects;

use std::sync::OnceLock;

use pumpkin_plugin_api::{Block, BlockTypeExt, Result as PluginResult};

use crate::keys::RegistryKey;

pub(crate) use effects::MiningEffects;

const TRACKED_ORES: &[&str] = &[
    "ancient_debris",
    "deepslate_diamond_ore",
    "diamond_ore",
    "deepslate_copper_ore",
    "deepslate_gold_ore",
    "deepslate_emerald_ore",
    "copper_ore",
    "deepslate_lapis_ore",
    "deepslate_iron_ore",
    "gold_ore",
    "nether_gold_ore",
    "emerald_ore",
    "iron_ore",
    "deepslate_redstone_ore",
    "lapis_ore",
    "deepslate_coal_ore",
    "redstone_ore",
    "coal_ore",
    "nether_quartz_ore",
    "gilded_blackstone",
];

static ORE_STATE_TABLE: OnceLock<OreStateTable> = OnceLock::new();

struct OreStateTable {
    words: Box<[u64]>,
}

impl OreStateTable {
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

    fn build() -> PluginResult<Self> {
        let state_count = Block::total_state_count() as usize;
        let mut state_ids = Vec::new();
        for &ore in TRACKED_ORES {
            let block = Block::of(ore)
                .ok_or_else(|| format!("Missing vanilla block definition minecraft:{ore}"))?;
            state_ids.extend(block.state_ids);
        }
        Ok(Self::from_state_ids(state_count, state_ids))
    }

    #[inline]
    fn contains(&self, state_id: u16) -> bool {
        let index = usize::from(state_id);
        self.words
            .get(index >> 6)
            .is_some_and(|word| (word & (1u64 << (index & 63))) != 0)
    }
}

/// Returns the list of unnamespaced `# Ores` block IDs tracked for Mining anti-exploit checks.
pub(crate) const fn tracked_ores() -> &'static [&'static str] {
    TRACKED_ORES
}

/// Precomputes the flat block-state bitset for tracked ores.
pub(crate) fn initialize() -> PluginResult<()> {
    let table = OreStateTable::build()?;
    let _ = ORE_STATE_TABLE.set(table);
    Ok(())
}

/// Returns whether `key` is a vanilla Minecraft pickaxe (rejecting custom namespaces).
pub(crate) fn is_pickaxe<'a>(key: impl Into<RegistryKey<'a>>) -> bool {
    matches!(
        key.into().vanilla(),
        Some(
            "wooden_pickaxe"
                | "stone_pickaxe"
                | "copper_pickaxe"
                | "iron_pickaxe"
                | "golden_pickaxe"
                | "diamond_pickaxe"
                | "netherite_pickaxe"
        )
    )
}

/// Returns whether a block belongs to the tracked `# Ores` list.
#[inline]
pub(crate) fn is_tracked_ore<'a>(block: impl Into<RegistryKey<'a>>) -> bool {
    matches!(
        block.into().vanilla(),
        Some(
            "ancient_debris"
                | "deepslate_diamond_ore"
                | "diamond_ore"
                | "deepslate_copper_ore"
                | "deepslate_gold_ore"
                | "deepslate_emerald_ore"
                | "copper_ore"
                | "deepslate_lapis_ore"
                | "deepslate_iron_ore"
                | "gold_ore"
                | "nether_gold_ore"
                | "emerald_ore"
                | "iron_ore"
                | "deepslate_redstone_ore"
                | "lapis_ore"
                | "deepslate_coal_ore"
                | "redstone_ore"
                | "coal_ore"
                | "nether_quartz_ore"
                | "gilded_blackstone"
        )
    )
}

/// Returns whether a block state ID belongs to a tracked `# Ores` block.
pub(crate) fn is_tracked_ore_state_id(state_id: u16) -> bool {
    let Some(table) = ORE_STATE_TABLE.get() else {
        tracing::error!("Mining ore state table is not initialized");
        return false;
    };
    table.contains(state_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_all_vanilla_pickaxes_and_rejects_other_items() {
        for key in [
            "wooden_pickaxe",
            "minecraft:wooden_pickaxe",
            "minecraft:stone_pickaxe",
            "minecraft:copper_pickaxe",
            "minecraft:iron_pickaxe",
            "minecraft:golden_pickaxe",
            "minecraft:diamond_pickaxe",
            "minecraft:netherite_pickaxe",
        ] {
            assert!(is_pickaxe(key), "{key}");
        }

        for key in [
            "minecraft:diamond_shovel",
            "minecraft:iron_axe",
            "minecraft:golden_hoe",
            "minecraft:air",
            "custom:diamond_pickaxe",
        ] {
            assert!(!is_pickaxe(key), "{key}");
        }
    }

    #[test]
    fn tracked_ores_match_ores_section_only() {
        for ore in [
            "ancient_debris",
            "minecraft:ancient_debris",
            "deepslate_diamond_ore",
            "diamond_ore",
            "minecraft:diamond_ore",
            "deepslate_copper_ore",
            "deepslate_gold_ore",
            "deepslate_emerald_ore",
            "copper_ore",
            "deepslate_lapis_ore",
            "deepslate_iron_ore",
            "gold_ore",
            "nether_gold_ore",
            "emerald_ore",
            "iron_ore",
            "deepslate_redstone_ore",
            "lapis_ore",
            "deepslate_coal_ore",
            "redstone_ore",
            "coal_ore",
            "nether_quartz_ore",
            "gilded_blackstone",
        ] {
            assert!(is_tracked_ore(ore), "{ore} should be tracked");
        }

        for non_ore in [
            "stone",
            "minecraft:stone",
            "deepslate",
            "obsidian",
            "amethyst_block",
            "stone_bricks",
            "dirt",
            "custom:diamond_ore",
        ] {
            assert!(!is_tracked_ore(non_ore), "{non_ore} should not be tracked");
        }
    }

    #[test]
    fn ore_state_table_matches_only_recorded_in_bounds_states() {
        let table = OreStateTable::from_state_ids(130, [0, 63, 64, 129, 130, 500]);

        for expected in [0, 63, 64, 129] {
            assert!(table.contains(expected), "{expected}");
        }
        for unexpected in [1, 62, 65, 128, 130, 191, 500, u16::MAX] {
            assert!(!table.contains(unexpected), "{unexpected}");
        }
    }

    #[test]
    #[ignore]
    #[allow(clippy::print_stdout)]
    fn bench_300ccu_mining_ore_state_table() {
        use std::hint::black_box;
        use std::time::Instant;

        let ore_states: Vec<u16> = (0u16..40).map(|i| 200 + i * 13).collect();
        let table = OreStateTable::from_state_ids(28_000, ore_states.iter().copied());

        let t_bitset = Instant::now();
        let mut hits = 0usize;
        for i in 0u32..200_000 {
            let state_id = if i % 6 == 0 {
                ore_states[(i as usize) % ore_states.len()]
            } else {
                ((i * 23) % 28_000) as u16
            };
            if table.contains(state_id) {
                hits += 1;
            }
        }
        black_box(hits);
        let bitset_elapsed = t_bitset.elapsed();

        let blocks = [
            "stone",
            "deepslate",
            "diamond_ore",
            "deepslate_iron_ore",
            "coal_ore",
            "ancient_debris",
            "dirt",
            "cobblestone",
        ];
        let t_name = Instant::now();
        let mut name_hits = 0usize;
        for i in 0usize..200_000 {
            if is_tracked_ore(blocks[i % blocks.len()]) {
                name_hits += 1;
            }
        }
        black_box(name_hits);
        let name_elapsed = t_name.elapsed();

        println!(
            "[BENCH] mining_ore_table_300ccu: 200k_state_bitset={:?}, 200k_is_tracked_ore={:?}",
            bitset_elapsed, name_elapsed
        );
    }
}
