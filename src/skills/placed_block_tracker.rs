use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use pumpkin_plugin_api::common::BlockPos;
use pumpkin_plugin_api::scheduler::{cancel_task, schedule_repeating_task};
use pumpkin_plugin_api::{Player, World};

use crate::fast_hash::{FxHashMap, FxHashSet};
use crate::keys::RegistryKey;

pub(crate) const PLACED_BLOCK_COOLDOWN: Duration = Duration::from_secs(15 * 60);
const CLEANUP_INTERVAL_TICKS: u64 = 20 * 15;
const MAX_CLEANUP_PER_RUN: usize = 2_048;
const MAX_TOMBSTONES_PER_RUN: usize = 8_192;

static TRACKED_COUNT: AtomicUsize = AtomicUsize::new(0);
static CLEANUP_TASK: Mutex<Option<u32>> = Mutex::new(None);
static TRACKED_BLOCKS: LazyLock<Mutex<FxHashSet<String>>> =
    LazyLock::new(|| Mutex::new(FxHashSet::default()));
static PLACED_BLOCKS: LazyLock<Mutex<PlacedBlockTracker>> =
    LazyLock::new(|| Mutex::new(PlacedBlockTracker::default()));

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
struct BlockKey {
    world_id: u32,
    x: i32,
    y: i32,
    z: i32,
}

#[derive(Default)]
struct PlacedBlockTracker {
    world_ids: FxHashMap<String, u32>,
    placed: FxHashMap<BlockKey, Instant>,
    expirations: VecDeque<(Instant, BlockKey)>,
}

impl PlacedBlockTracker {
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
        let Some(expires_at) = now.checked_add(PLACED_BLOCK_COOLDOWN) else {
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
        let removed = self.placed.remove(&key);
        if self.placed.is_empty() {
            self.expirations.clear();
        }
        removed.is_some_and(|expires_at| now < expires_at)
    }

    fn cleanup(&mut self, now: Instant, max_entries: usize) {
        if self.placed.is_empty() {
            self.expirations.clear();
            return;
        }
        let mut live_removed = 0usize;
        let mut tombstones_skipped = 0usize;
        while live_removed < max_entries && tombstones_skipped < MAX_TOMBSTONES_PER_RUN {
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
                live_removed += 1;
            } else {
                tombstones_skipped += 1;
            }
        }
        if self.placed.is_empty() {
            self.expirations.clear();
        } else if self.expirations.len() > self.placed.len().max(1024).saturating_mul(4) {
            self.expirations
                .retain(|&(expires_at, key)| self.placed.get(&key) == Some(&expires_at));
        }
    }

    fn clear(&mut self) {
        self.world_ids.clear();
        self.placed.clear();
        self.expirations.clear();
    }
}

/// Replaces the set of normalized block IDs recorded on player placement.
pub(crate) fn initialize(tracked_blocks: impl IntoIterator<Item = String>) {
    let mut set = TRACKED_BLOCKS.lock().expect("tracked blocks lock");
    set.clear();
    for block in tracked_blocks {
        set.insert(RegistryKey::new(&block).normalized().to_owned());
    }
}

/// Reports whether `block` is currently tracked on player placement.
pub(crate) fn is_tracked_block<'a>(block: impl Into<RegistryKey<'a>>) -> bool {
    TRACKED_BLOCKS
        .lock()
        .expect("tracked blocks lock")
        .contains(block.into().normalized())
}

#[inline]
pub(crate) fn has_tracked_placements() -> bool {
    TRACKED_COUNT.load(Ordering::Relaxed) > 0
}

pub(crate) fn schedule_cleanup() {
    let task_id =
        schedule_repeating_task(CLEANUP_INTERVAL_TICKS, CLEANUP_INTERVAL_TICKS, |_| async {
            if !has_tracked_placements() {
                return;
            }
            let now = Instant::now();
            let mut tracker = PLACED_BLOCKS.lock().expect("placed block tracker lock");
            tracker.cleanup(now, MAX_CLEANUP_PER_RUN);
            TRACKED_COUNT.store(tracker.placed.len(), Ordering::Relaxed);
        });
    let previous = CLEANUP_TASK
        .lock()
        .expect("placed block cleanup lock")
        .replace(task_id);
    if let Some(previous) = previous {
        cancel_task(previous);
    }
}

/// Records a player placement when `block` belongs to the registered tracked-block set.
pub(crate) fn record_placement(player: &Player, block: &str, pos: BlockPos) {
    if !is_tracked_block(block) {
        return;
    }
    let world = player.get_world().get_id();
    let now = Instant::now();
    let mut tracker = PLACED_BLOCKS.lock().expect("placed block tracker lock");
    tracker.record_at(&world, pos, now);
    TRACKED_COUNT.store(tracker.placed.len(), Ordering::Relaxed);
}

/// Reports whether `pos` in `world` was recently placed by a player, without consuming it.
pub(crate) fn is_recently_placed(world: &World, pos: BlockPos) -> bool {
    if !has_tracked_placements() {
        return false;
    }
    let world_id = world.get_id();
    let now = Instant::now();
    PLACED_BLOCKS
        .lock()
        .expect("placed block tracker lock")
        .is_recently_placed_at(&world_id, pos, now)
}

/// Consumes any tracked placement at `pos` in `world` and reports whether it was still active.
pub(crate) fn take_recent_placement(world: &World, pos: BlockPos) -> bool {
    if !has_tracked_placements() {
        return false;
    }
    let world_id = world.get_id();
    let now = Instant::now();
    let mut tracker = PLACED_BLOCKS.lock().expect("placed block tracker lock");
    let was_recent = tracker.take_recent_placement_at(&world_id, pos, now);
    TRACKED_COUNT.store(tracker.placed.len(), Ordering::Relaxed);
    was_recent
}

pub(crate) fn clear() {
    let previous = CLEANUP_TASK
        .lock()
        .expect("placed block cleanup lock")
        .take();
    if let Some(task_id) = previous {
        cancel_task(task_id);
    }
    PLACED_BLOCKS
        .lock()
        .expect("placed block tracker lock")
        .clear();
    TRACKED_BLOCKS.lock().expect("tracked blocks lock").clear();
    TRACKED_COUNT.store(0, Ordering::Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pos(x: i32, y: i32, z: i32) -> BlockPos {
        BlockPos { x, y, z }
    }

    #[test]
    fn reports_placement_during_cooldown_and_not_after_expiry() {
        let mut tracker = PlacedBlockTracker::default();
        let start = Instant::now();
        let target = pos(10, 64, -20);
        let before_expiry = start + PLACED_BLOCK_COOLDOWN - Duration::from_secs(1);

        tracker.record_at("overworld", target, start);
        assert!(tracker.is_recently_placed_at("overworld", target, before_expiry));
        assert!(!tracker.is_recently_placed_at("overworld", target, start + PLACED_BLOCK_COOLDOWN));
    }

    #[test]
    fn non_consuming_check_leaves_placement_for_consuming_drop_check() {
        let mut tracker = PlacedBlockTracker::default();
        let start = Instant::now();
        let target = pos(10, 64, -20);

        tracker.record_at("overworld", target, start);
        assert!(tracker.is_recently_placed_at("overworld", target, start));
        assert!(tracker.take_recent_placement_at("overworld", target, start));
        assert!(!tracker.is_recently_placed_at("overworld", target, start));
        assert!(!tracker.take_recent_placement_at("overworld", target, start));

        tracker.record_at("overworld", target, start);
        assert!(!tracker.take_recent_placement_at(
            "overworld",
            target,
            start + PLACED_BLOCK_COOLDOWN
        ));
    }

    #[test]
    fn isolates_positions_across_worlds() {
        let mut tracker = PlacedBlockTracker::default();
        let start = Instant::now();
        let target = pos(1, 2, 3);

        tracker.record_at("overworld", target, start);
        assert!(!tracker.is_recently_placed_at("the_nether", target, start));
        assert!(tracker.is_recently_placed_at("overworld", target, start));
    }

    #[test]
    fn cleanup_keeps_newer_replacement_at_same_position() {
        let mut tracker = PlacedBlockTracker::default();
        let start = Instant::now();
        let target = pos(5, 12, 9);

        tracker.record_at("overworld", target, start);
        let replaced_at = start + Duration::from_secs(60);
        tracker.record_at("overworld", target, replaced_at);

        tracker.cleanup(start + PLACED_BLOCK_COOLDOWN, MAX_CLEANUP_PER_RUN);
        assert_eq!(tracker.placed.len(), 1);
        assert!(tracker.is_recently_placed_at(
            "overworld",
            target,
            start + PLACED_BLOCK_COOLDOWN + Duration::from_secs(30),
        ));
    }

    #[test]
    fn cleanup_respects_per_run_budget() {
        let mut tracker = PlacedBlockTracker::default();
        let start = Instant::now();

        for i in 0..5 {
            tracker.record_at("overworld", pos(i, 64, 0), start);
        }

        let after_expiry = start + PLACED_BLOCK_COOLDOWN;
        tracker.cleanup(after_expiry, 2);
        assert_eq!(tracker.placed.len(), 3);
        assert_eq!(tracker.expirations.len(), 3);

        tracker.cleanup(after_expiry, 10);
        assert!(tracker.placed.is_empty());
        assert!(tracker.expirations.is_empty());
    }

    #[test]
    fn initializes_and_clears_tracked_block_registry() {
        initialize(["minecraft:diamond_ore".to_owned(), "dirt".to_owned()]);
        assert!(is_tracked_block("diamond_ore"));
        assert!(is_tracked_block("minecraft:dirt"));
        assert!(!is_tracked_block("stone"));

        TRACKED_BLOCKS.lock().unwrap().clear();
        assert!(!is_tracked_block("dirt"));
    }

    #[test]
    #[ignore]
    #[allow(clippy::print_stdout)]
    fn bench_300ccu_placed_block_tracker() {
        use std::hint::black_box;

        let mut tracked_set: FxHashSet<String> = crate::skills::mining::tracked_ores()
            .iter()
            .map(|&ore| ore.to_owned())
            .collect();
        for block in [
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
        ] {
            tracked_set.insert(block.to_owned());
        }

        let mut tracker = PlacedBlockTracker::default();
        let now = Instant::now();
        let worlds = ["overworld", "the_nether", "the_end"];
        for i in 0i32..10_000 {
            let world = worlds[(i as usize) % worlds.len()];
            tracker.record_at(world, pos(i, 64, i * 2), now);
        }

        let blocks = [
            "minecraft:stone",
            "minecraft:deepslate",
            "minecraft:diamond_ore",
            "minecraft:deepslate_iron_ore",
            "minecraft:dirt",
            "minecraft:gravel",
            "minecraft:cobblestone",
            "minecraft:ancient_debris",
            "minecraft:sand",
            "minecraft:coal_ore",
        ];

        let t_hot = Instant::now();
        let mut hits = 0usize;
        for i in 0i32..100_000 {
            let b = blocks[(i as usize) % blocks.len()];
            let world = worlds[(i as usize) % worlds.len()];
            if tracked_set.contains(RegistryKey::new(b).normalized())
                && tracker.is_recently_placed_at(world, pos(i % 20_000, 64, (i % 20_000) * 2), now)
            {
                hits += 1;
            }
        }
        black_box(hits);
        let hot_elapsed = t_hot.elapsed();

        // Simulate 10k place + drop-consume cycles producing tombstones in the expiration queue.
        let t_churn = Instant::now();
        let mut consumed = 0usize;
        for i in 0i32..10_000 {
            let world = worlds[(i as usize) % worlds.len()];
            let p = pos(50_000 + i, 70, i);
            tracker.record_at(world, p, now);
            if tracker.take_recent_placement_at(world, p, now) {
                consumed += 1;
            }
        }
        black_box(consumed);
        let churn_elapsed = t_churn.elapsed();

        // Drain all 10k remaining live entries + 10k tombstones via bounded cleanup runs.
        let after_expiry = now + PLACED_BLOCK_COOLDOWN + Duration::from_secs(1);
        let t_cleanup = Instant::now();
        let mut cleanup_runs = 0usize;
        while !tracker.placed.is_empty() {
            tracker.cleanup(after_expiry, MAX_CLEANUP_PER_RUN);
            cleanup_runs += 1;
        }
        let cleanup_elapsed = t_cleanup.elapsed();

        println!(
            "[BENCH] placed_block_tracker_300ccu: 100k_filter+check={:?}, 10k_record+take={:?}, drain_10k_live+10k_tombstones={:?} (runs={})",
            hot_elapsed, churn_elapsed, cleanup_elapsed, cleanup_runs
        );
    }
}
