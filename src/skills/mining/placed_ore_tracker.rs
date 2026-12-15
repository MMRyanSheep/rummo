use std::collections::{HashMap, VecDeque};
use std::sync::{LazyLock, Mutex, OnceLock};
use std::time::{Duration, Instant};

use pumpkin_plugin_api::common::BlockPos;
use pumpkin_plugin_api::scheduler::schedule_repeating_task;
use pumpkin_plugin_api::{Block, BlockTypeExt, Player, Result as PluginResult, World};

const PLACED_ORE_COOLDOWN: Duration = Duration::from_secs(15 * 60);
const CLEANUP_INTERVAL_TICKS: u64 = 20 * 60;
const MAX_CLEANUP_PER_RUN: usize = 2_048;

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
static PLACED_ORES: LazyLock<Mutex<PlacedOreTracker>> =
    LazyLock::new(|| Mutex::new(PlacedOreTracker::default()));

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
            let key = format!("minecraft:{ore}");
            let block =
                Block::of(&key).ok_or_else(|| format!("Missing vanilla block definition {key}"))?;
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

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
struct BlockKey {
    world_id: u32,
    x: i32,
    y: i32,
    z: i32,
}

#[derive(Default)]
struct PlacedOreTracker {
    world_ids: HashMap<String, u32>,
    placed: HashMap<BlockKey, Instant>,
    expirations: VecDeque<(Instant, BlockKey)>,
}

impl PlacedOreTracker {
    fn intern_world(&mut self, world: &str) -> u32 {
        if let Some(&id) = self.world_ids.get(world) {
            return id;
        }
        let id = self.world_ids.len() as u32;
        self.world_ids.insert(world.to_owned(), id);
        id
    }

    fn key_for_existing_world(&self, world: &str, pos: BlockPos) -> Option<BlockKey> {
        let &world_id = self.world_ids.get(world)?;
        Some(BlockKey {
            world_id,
            x: pos.x,
            y: pos.y,
            z: pos.z,
        })
    }

    fn record_at(&mut self, world: &str, pos: BlockPos, now: Instant) {
        let Some(expires_at) = now.checked_add(PLACED_ORE_COOLDOWN) else {
            return;
        };
        let key = BlockKey {
            world_id: self.intern_world(world),
            x: pos.x,
            y: pos.y,
            z: pos.z,
        };
        self.placed.insert(key, expires_at);
        self.expirations.push_back((expires_at, key));
    }

    /// Reports whether a placement at `pos` is still in its cooldown, without consuming it.
    fn is_recently_placed_at(&self, world: &str, pos: BlockPos, now: Instant) -> bool {
        let Some(key) = self.key_for_existing_world(world, pos) else {
            return false;
        };
        self.placed
            .get(&key)
            .is_some_and(|&expires_at| now < expires_at)
    }

    /// Consumes any tracked placement at `pos` and reports whether it was still in its cooldown.
    fn take_recent_placement_at(&mut self, world: &str, pos: BlockPos, now: Instant) -> bool {
        let Some(key) = self.key_for_existing_world(world, pos) else {
            return false;
        };
        self.placed
            .remove(&key)
            .is_some_and(|expires_at| now < expires_at)
    }

    fn cleanup(&mut self, now: Instant, max_entries: usize) {
        for _ in 0..max_entries {
            let Some(&(expires_at, key)) = self.expirations.front() else {
                break;
            };
            if expires_at > now {
                break;
            }
            self.expirations.pop_front();
            if self
                .placed
                .get(&key)
                .is_some_and(|&current| current == expires_at)
            {
                self.placed.remove(&key);
            }
        }
    }

    fn clear(&mut self) {
        self.world_ids.clear();
        self.placed.clear();
        self.expirations.clear();
    }
}

/// Precomputes the flat block-state bitset for tracked ores.
pub(crate) fn initialize() -> PluginResult<()> {
    let table = OreStateTable::build()?;
    let _ = ORE_STATE_TABLE.set(table);
    Ok(())
}

pub(crate) fn block_id(block: &str) -> &str {
    block.strip_prefix("minecraft:").unwrap_or(block)
}

/// Returns whether a block belongs to the tracked `# Ores` list.
pub(crate) fn is_tracked_ore(block: &str) -> bool {
    TRACKED_ORES.contains(&block_id(block))
}

/// Returns whether a block state ID belongs to a tracked `# Ores` block.
pub(crate) fn is_tracked_ore_state_id(state_id: u16) -> bool {
    let Some(table) = ORE_STATE_TABLE.get() else {
        tracing::error!("Placed ore state table is not initialized");
        return false;
    };
    table.contains(state_id)
}

fn has_tracked_placements() -> bool {
    !PLACED_ORES
        .lock()
        .expect("placed ore tracker lock")
        .placed
        .is_empty()
}

pub(crate) fn schedule_cleanup() {
    schedule_repeating_task(CLEANUP_INTERVAL_TICKS, CLEANUP_INTERVAL_TICKS, |_| async {
        let now = Instant::now();
        PLACED_ORES
            .lock()
            .expect("placed ore tracker lock")
            .cleanup(now, MAX_CLEANUP_PER_RUN);
    });
}

pub(crate) fn record_placement(player: &Player, block: &str, pos: BlockPos) {
    if !is_tracked_ore(block) {
        return;
    }
    let world = player.get_world().get_id();
    let now = Instant::now();
    PLACED_ORES
        .lock()
        .expect("placed ore tracker lock")
        .record_at(&world, pos, now);
}

/// Reports whether breaking `block` at `pos` may award mining experience.
///
/// This does not consume the placement: the block break event fires before the drop event,
/// and `can_multiply_drops_by_state_id` still needs to see it.
pub(crate) fn can_gain_experience(player: &Player, block: &str, pos: BlockPos) -> bool {
    if !is_tracked_ore(block) || !has_tracked_placements() {
        return true;
    }
    let world = player.get_world().get_id();
    let now = Instant::now();
    !PLACED_ORES
        .lock()
        .expect("placed ore tracker lock")
        .is_recently_placed_at(&world, pos, now)
}

/// Reports whether the drops of `state_id` broken at `pos` may be multiplied.
///
/// Only tracked ores that were not recently placed by a player qualify. Consumes the placement.
pub(crate) fn can_multiply_drops_by_state_id(world: &World, state_id: u16, pos: BlockPos) -> bool {
    if !is_tracked_ore_state_id(state_id) {
        return false;
    }
    if !has_tracked_placements() {
        return true;
    }
    let world_id = world.get_id();
    let now = Instant::now();
    !PLACED_ORES
        .lock()
        .expect("placed ore tracker lock")
        .take_recent_placement_at(&world_id, pos, now)
}

pub(crate) fn clear() {
    PLACED_ORES.lock().expect("placed ore tracker lock").clear();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pos(x: i32, y: i32, z: i32) -> BlockPos {
        BlockPos { x, y, z }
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
        ] {
            assert!(!is_tracked_ore(non_ore), "{non_ore} should not be tracked");
        }
    }

    #[test]
    fn reports_placement_during_cooldown_and_not_after_expiry() {
        let mut tracker = PlacedOreTracker::default();
        let start = Instant::now();
        let target = pos(10, 64, -20);
        let before_expiry = start + PLACED_ORE_COOLDOWN - Duration::from_secs(1);

        tracker.record_at("overworld", target, start);
        assert!(tracker.is_recently_placed_at("overworld", target, before_expiry));
        assert!(!tracker.is_recently_placed_at("overworld", target, start + PLACED_ORE_COOLDOWN));
    }

    #[test]
    fn experience_check_leaves_placement_for_drop_check() {
        let mut tracker = PlacedOreTracker::default();
        let start = Instant::now();
        let target = pos(10, 64, -20);

        tracker.record_at("overworld", target, start);
        // The block break event checks experience first and must not consume the placement,
        // so the drop event that follows still refuses to multiply drops.
        assert!(tracker.is_recently_placed_at("overworld", target, start));
        assert!(tracker.take_recent_placement_at("overworld", target, start));
        // Consumed by the drop check, so a later break without re-placement is allowed.
        assert!(!tracker.is_recently_placed_at("overworld", target, start));
        assert!(!tracker.take_recent_placement_at("overworld", target, start));

        tracker.record_at("overworld", target, start);
        assert!(!tracker.take_recent_placement_at(
            "overworld",
            target,
            start + PLACED_ORE_COOLDOWN
        ));
    }

    #[test]
    fn isolates_positions_across_worlds() {
        let mut tracker = PlacedOreTracker::default();
        let start = Instant::now();
        let target = pos(1, 2, 3);

        tracker.record_at("overworld", target, start);
        assert!(!tracker.is_recently_placed_at("the_nether", target, start));
        assert!(tracker.is_recently_placed_at("overworld", target, start));
    }

    #[test]
    fn cleanup_keeps_newer_replacement_at_same_position() {
        let mut tracker = PlacedOreTracker::default();
        let start = Instant::now();
        let target = pos(5, 12, 9);

        tracker.record_at("overworld", target, start);
        let replaced_at = start + Duration::from_secs(60);
        tracker.record_at("overworld", target, replaced_at);

        // First entry expires at start + 15m, but replacement is still valid until start + 16m.
        tracker.cleanup(start + PLACED_ORE_COOLDOWN, MAX_CLEANUP_PER_RUN);
        assert_eq!(tracker.placed.len(), 1);
        assert!(tracker.is_recently_placed_at(
            "overworld",
            target,
            start + PLACED_ORE_COOLDOWN + Duration::from_secs(30),
        ));
    }

    #[test]
    fn cleanup_respects_per_run_budget() {
        let mut tracker = PlacedOreTracker::default();
        let start = Instant::now();

        for i in 0..5 {
            tracker.record_at("overworld", pos(i, 64, 0), start);
        }

        let after_expiry = start + PLACED_ORE_COOLDOWN;
        tracker.cleanup(after_expiry, 2);
        assert_eq!(tracker.placed.len(), 3);
        assert_eq!(tracker.expirations.len(), 3);

        tracker.cleanup(after_expiry, 10);
        assert!(tracker.placed.is_empty());
        assert!(tracker.expirations.is_empty());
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
}
