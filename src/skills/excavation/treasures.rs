use std::sync::Arc;

use pumpkin_plugin_api::Block;

use super::config::{ExcavationConfig, TreasureEntry};
use crate::fast_hash::FxHashMap;
use crate::skills::block_experience::BlockExperienceConfig;

/// One rolled Archaeology treasure drop.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct RolledTreasure<'a> {
    pub(crate) item: &'a str,
    pub(crate) amount: u8,
    pub(crate) xp: u32,
}

/// Precomputed block-state lookup for O(1) Excavation treasure rolling and placed-block gating.
pub(crate) struct ExcavationTreasureIndex {
    config: Arc<ExcavationConfig>,
    /// Flat `state_id -> block_slot` index into `block_treasures` for treasure-bearing blocks.
    state_to_block: Box<[Option<u16>]>,
    /// Bitset of all block state IDs tracked by Excavation (XP blocks + treasure blocks).
    tracked_states: Box<[u64]>,
    /// Per-block list of indices into `config.treasures`, sorted by `level` ascending.
    block_treasures: Box<[Box<[usize]>]>,
}

impl ExcavationTreasureIndex {
    /// Builds the lookup tables from the live Pumpkin block registry.
    pub(crate) fn build(config: Arc<ExcavationConfig>, experience: &BlockExperienceConfig) -> Self {
        let state_count = Block::total_state_count() as usize;
        let mut block_states: Vec<(String, Vec<u16>)> = Vec::new();
        let mut seen_blocks = crate::fast_hash::FxHashSet::default();

        for (id, _) in experience.iter_excavation() {
            if seen_blocks.insert(id.to_owned()) {
                block_states.push((id.to_owned(), states_for_vanilla_block(id)));
            }
        }
        for id in config.referenced_blocks() {
            if seen_blocks.insert(id.to_owned()) {
                block_states.push((id.to_owned(), states_for_vanilla_block(id)));
            }
        }

        Self::from_parts(config, state_count, &block_states)
    }

    fn from_parts(
        config: Arc<ExcavationConfig>,
        state_count: usize,
        block_states: &[(String, Vec<u16>)],
    ) -> Self {
        let mut tracked_states = vec![0u64; state_count.div_ceil(u64::BITS as usize)];
        let mut state_to_block = vec![None; state_count];

        let mut treasure_slots: FxHashMap<&str, Vec<usize>> = FxHashMap::default();
        for (treasure_idx, entry) in config.treasures.iter().enumerate() {
            for block in &entry.blocks {
                treasure_slots
                    .entry(block.as_str())
                    .or_default()
                    .push(treasure_idx);
            }
        }

        let mut block_treasures: Vec<Box<[usize]>> = Vec::with_capacity(treasure_slots.len());
        let mut block_slot_by_name: FxHashMap<&str, u16> = FxHashMap::default();
        for (block_name, mut indices) in treasure_slots {
            indices.sort_by_key(|&idx| config.treasures[idx].level);
            let Ok(slot) = u16::try_from(block_treasures.len()) else {
                tracing::error!(block = block_name, "Too many distinct excavation blocks");
                break;
            };
            block_treasures.push(indices.into_boxed_slice());
            block_slot_by_name.insert(block_name, slot);
        }

        for (block_name, states) in block_states {
            let slot = block_slot_by_name.get(block_name.as_str()).copied();
            for &state_id in states {
                let index = usize::from(state_id);
                if index >= state_count {
                    continue;
                }
                tracked_states[index >> 6] |= 1u64 << (index & 63);
                if let Some(slot) = slot {
                    state_to_block[index] = Some(slot);
                }
            }
        }

        Self {
            config,
            state_to_block: state_to_block.into_boxed_slice(),
            tracked_states: tracked_states.into_boxed_slice(),
            block_treasures: block_treasures.into_boxed_slice(),
        }
    }

    /// Reports whether `state_id` belongs to any Excavation experience or treasure block.
    #[inline]
    pub(crate) fn is_excavation_state_id(&self, state_id: u16) -> bool {
        let index = usize::from(state_id);
        self.tracked_states
            .get(index >> 6)
            .is_some_and(|word| (word & (1u64 << (index & 63))) != 0)
    }

    /// Independently rolls every eligible Archaeology treasure for `state_id` at `level`.
    pub(crate) fn roll_for_state_id(
        &self,
        state_id: u16,
        level: u32,
        giga_drill_breaker: bool,
    ) -> Vec<RolledTreasure<'_>> {
        self.roll_for_state_id_with(state_id, level, giga_drill_breaker, fastrand::f64)
    }

    fn roll_for_state_id_with(
        &self,
        state_id: u16,
        level: u32,
        giga_drill_breaker: bool,
        mut draw: impl FnMut() -> f64,
    ) -> Vec<RolledTreasure<'_>> {
        let Some(slot) = self
            .state_to_block
            .get(usize::from(state_id))
            .copied()
            .flatten()
        else {
            return Vec::new();
        };
        let Some(indices) = self.block_treasures.get(usize::from(slot)) else {
            return Vec::new();
        };
        let multiplier = self.config.giga_drill_breaker.treasure_chance_multiplier;
        let mut drops = Vec::new();
        for &treasure_idx in indices.iter() {
            let entry = &self.config.treasures[treasure_idx];
            if entry.level > level {
                // Sorted ascending by unlock level, so remaining entries are also locked.
                break;
            }
            let chance = effective_chance(entry, giga_drill_breaker, multiplier);
            if chance > 0.0 && draw() < chance {
                drops.push(RolledTreasure {
                    item: entry.item.as_str(),
                    amount: entry.amount,
                    xp: entry.xp,
                });
            }
        }
        drops
    }
}

/// Computes the effective drop probability in `[0.0, 1.0]` for a treasure entry.
pub(crate) fn effective_chance(
    entry: &TreasureEntry,
    giga_drill_breaker: bool,
    multiplier: f64,
) -> f64 {
    let raw = if giga_drill_breaker {
        entry.chance * multiplier
    } else {
        entry.chance
    };
    if !raw.is_finite() {
        return 0.0;
    }
    raw.clamp(0.0, 1.0)
}

fn states_for_vanilla_block(id: &str) -> Vec<u16> {
    let key = format!("minecraft:{id}");
    Block::from_name(&key)
        .map(|block| block.state_ids)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skills::excavation::config::GigaDrillBreakerConfig;

    fn sample_config() -> Arc<ExcavationConfig> {
        Arc::new(ExcavationConfig {
            giga_drill_breaker: GigaDrillBreakerConfig {
                treasure_chance_multiplier: 3.0,
                xp_multiplier: 3.0,
            },
            treasures: vec![
                TreasureEntry {
                    item: "minecraft:diamond".to_owned(),
                    amount: 1,
                    level: 35,
                    chance: 0.10,
                    xp: 1000,
                    blocks: vec!["dirt".to_owned()],
                },
                TreasureEntry {
                    item: "minecraft:string".to_owned(),
                    amount: 2,
                    level: 1,
                    chance: 0.20,
                    xp: 20,
                    blocks: vec!["dirt".to_owned()],
                },
                TreasureEntry {
                    item: "minecraft:gunpowder".to_owned(),
                    amount: 1,
                    level: 10,
                    chance: 0.50,
                    xp: 30,
                    blocks: vec!["gravel".to_owned()],
                },
            ],
        })
    }

    #[test]
    fn rolls_independent_treasures_respecting_unlock_levels_and_block_types() {
        let index = ExcavationTreasureIndex::from_parts(
            sample_config(),
            20,
            &[
                ("dirt".to_owned(), vec![1, 2]),
                ("gravel".to_owned(), vec![5]),
                ("snow".to_owned(), vec![9]),
            ],
        );

        assert!(index.is_excavation_state_id(1));
        assert!(index.is_excavation_state_id(5));
        assert!(index.is_excavation_state_id(9));
        assert!(!index.is_excavation_state_id(10));

        // At level 10 on dirt, only string (lv.1) is eligible; diamond (lv.35) is locked.
        let drops = index.roll_for_state_id_with(1, 10, false, || 0.05);
        assert_eq!(
            drops,
            vec![RolledTreasure {
                item: "minecraft:string",
                amount: 2,
                xp: 20,
            }]
        );

        // At level 35 on dirt, both string and diamond roll independently and can both drop.
        let drops = index.roll_for_state_id_with(2, 35, false, || 0.05);
        assert_eq!(
            drops,
            vec![
                RolledTreasure {
                    item: "minecraft:string",
                    amount: 2,
                    xp: 20,
                },
                RolledTreasure {
                    item: "minecraft:diamond",
                    amount: 1,
                    xp: 1000,
                },
            ]
        );

        // Snow is a tracked excavation block (XP) with no configured treasures.
        assert!(
            index
                .roll_for_state_id_with(9, 100, true, || 0.0)
                .is_empty()
        );
        // Gravel drops only gunpowder when unlocked.
        assert!(index.roll_for_state_id_with(5, 9, false, || 0.0).is_empty());
        assert_eq!(
            index.roll_for_state_id_with(5, 10, false, || 0.49),
            vec![RolledTreasure {
                item: "minecraft:gunpowder",
                amount: 1,
                xp: 30,
            }]
        );
    }

    #[test]
    fn applies_giga_drill_breaker_chance_multiplier_and_clamps_to_one() {
        let index = ExcavationTreasureIndex::from_parts(
            sample_config(),
            20,
            &[("dirt".to_owned(), vec![1]), ("gravel".to_owned(), vec![5])],
        );

        // Base diamond chance is 0.10, boosted to 0.30 during Giga Drill Breaker.
        assert!(
            index
                .roll_for_state_id_with(1, 35, false, || 0.25)
                .is_empty()
        );
        let boosted = index.roll_for_state_id_with(1, 35, true, || 0.25);
        assert_eq!(boosted.len(), 2);

        // Gunpowder base chance 0.50 * 3.0 = 1.50 -> clamped to 1.0 (always drops for draw < 1.0).
        let clamped = index.roll_for_state_id_with(5, 10, true, || 0.9999);
        assert_eq!(clamped.len(), 1);
        assert_eq!(clamped[0].item, "minecraft:gunpowder");
    }

    #[test]
    #[ignore]
    #[allow(clippy::print_stdout)]
    fn bench_300ccu_excavation_treasure_index() {
        use std::hint::black_box;
        use std::time::Instant;

        // Realistic Minecraft block-state space (~28,000 states) with the full 20-treasure config.
        let config = Arc::new(ExcavationConfig::bundled_default());
        let excavation_blocks = [
            "dirt",
            "grass_block",
            "coarse_dirt",
            "rooted_dirt",
            "sand",
            "red_sand",
            "gravel",
            "clay",
            "mud",
            "muddy_mangrove_roots",
            "mycelium",
            "podzol",
            "soul_sand",
            "soul_soil",
            "snow",
            "snow_block",
        ];
        let mut block_states = Vec::with_capacity(excavation_blocks.len());
        let mut excavation_state_ids = Vec::new();
        for (idx, &name) in excavation_blocks.iter().enumerate() {
            let base = (idx as u16) * 20 + 100;
            let states = vec![base, base + 1, base + 2, base + 3];
            excavation_state_ids.push(base);
            block_states.push((name.to_owned(), states));
        }

        let index = ExcavationTreasureIndex::from_parts(config, 28_000, &block_states);

        // 200k BlockDropItemEvent state-ID bitset checks (~85% non-excavation misses, ~15% hits).
        let t_bitset = Instant::now();
        let mut matched = 0usize;
        for i in 0u32..200_000 {
            let state_id = if i % 7 == 0 {
                excavation_state_ids[(i as usize) % excavation_state_ids.len()]
            } else {
                ((i * 13) % 27_500) as u16 + 500
            };
            if index.is_excavation_state_id(state_id) {
                matched += 1;
            }
        }
        black_box(matched);
        let bitset_elapsed = t_bitset.elapsed();

        // 50k full Archaeology treasure rolls across levels 1..=100 and Giga Drill Breaker on/off.
        let t_roll = Instant::now();
        let mut total_drops = 0usize;
        let mut total_xp = 0u64;
        for i in 0u32..50_000 {
            let state_id = excavation_state_ids[(i as usize) % excavation_state_ids.len()];
            let level = (i % 100) + 1;
            let giga = i % 5 == 0;
            let drops = index.roll_for_state_id(state_id, level, giga);
            total_drops += drops.len();
            for drop in drops {
                total_xp += u64::from(drop.xp);
            }
        }
        black_box((total_drops, total_xp));
        let roll_elapsed = t_roll.elapsed();

        println!(
            "[BENCH] excavation_300ccu: 200k_state_bitset={:?}, 50k_treasure_roll={:?} (drops={})",
            bitset_elapsed, roll_elapsed, total_drops
        );
    }
}
