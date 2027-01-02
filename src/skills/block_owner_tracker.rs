use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use pumpkin_plugin_api::common::BlockPos;
use pumpkin_plugin_api::scheduler::{cancel_task, schedule_repeating_task};
use pumpkin_plugin_api::{Player, World};

use crate::fast_hash::{FxBuildHasher, FxHashMap};
use crate::skills::skill_manager::player_uuid;

const OWNER_TTL: Duration = Duration::from_secs(30 * 60);
const CLEANUP_INTERVAL_TICKS: u64 = 20 * 60 * 5;

static CLEANUP_TASK: Mutex<Option<u32>> = Mutex::new(None);
pub(crate) static BREWING_STANDS: BlockOwnerTracker = BlockOwnerTracker::new();
pub(crate) static FURNACES: BlockOwnerTracker = BlockOwnerTracker::new();

type BlockKey = (u32, i32, i32, i32);

#[derive(Clone, Copy)]
struct BlockOwner {
    player_uuid: u128,
    expires_at: Instant,
}

struct State {
    world_names: Vec<Arc<str>>,
    open_blocks: FxHashMap<u128, BlockKey>,
    block_owners: FxHashMap<BlockKey, BlockOwner>,
}

impl State {
    const fn new() -> Self {
        Self {
            world_names: Vec::new(),
            open_blocks: FxHashMap::with_hasher(FxBuildHasher::new()),
            block_owners: FxHashMap::with_hasher(FxBuildHasher::new()),
        }
    }

    fn world_id(&self, world: &str) -> Option<u32> {
        self.world_names
            .iter()
            .position(|name| name.as_ref() == world)
            .map(|id| id as u32)
    }

    fn intern_world(&mut self, world: &str) -> u32 {
        if let Some(id) = self.world_id(world) {
            return id;
        }
        let id = self.world_names.len() as u32;
        self.world_names.push(Arc::from(world));
        id
    }

    fn key_for_world(&self, world: &str, pos: BlockPos) -> Option<BlockKey> {
        Some((self.world_id(world)?, pos.x, pos.y, pos.z))
    }
}

/// Process-global tracker pairing currently open container blocks with TTL-scoped block owners.
pub(crate) struct BlockOwnerTracker {
    open_count: AtomicUsize,
    owner_count: AtomicUsize,
    state: Mutex<State>,
}

impl BlockOwnerTracker {
    const fn new() -> Self {
        Self {
            open_count: AtomicUsize::new(0),
            owner_count: AtomicUsize::new(0),
            state: Mutex::new(State::new()),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().expect("block owner tracker lock")
    }

    #[inline]
    pub(crate) fn has_open(&self) -> bool {
        self.open_count.load(Ordering::Relaxed) > 0
    }

    #[inline]
    pub(crate) fn has_owners(&self) -> bool {
        self.owner_count.load(Ordering::Relaxed) > 0
    }

    pub(crate) fn record_open(&self, player: &Player, world: &World, pos: BlockPos) {
        self.record_open_uuid(player_uuid(player), &world.get_id(), pos);
    }

    fn record_open_uuid(&self, uuid: u128, world: &str, pos: BlockPos) {
        let mut state = self.lock();
        let world_id = state.intern_world(world);
        state
            .open_blocks
            .insert(uuid, (world_id, pos.x, pos.y, pos.z));
        self.open_count
            .store(state.open_blocks.len(), Ordering::Relaxed);
    }

    pub(crate) fn clear_open(&self, player: &Player) {
        if !self.has_open() {
            return;
        }
        self.clear_open_uuid(player_uuid(player));
    }

    pub(crate) fn clear_open_uuid(&self, uuid: u128) {
        if !self.has_open() {
            return;
        }
        let mut state = self.lock();
        state.open_blocks.remove(&uuid);
        self.open_count
            .store(state.open_blocks.len(), Ordering::Relaxed);
    }

    pub(crate) fn get_open_uuid(&self, uuid: u128) -> Option<(Arc<str>, BlockPos)> {
        if !self.has_open() {
            return None;
        }
        let state = self.lock();
        let &(world_id, x, y, z) = state.open_blocks.get(&uuid)?;
        let world = Arc::clone(state.world_names.get(world_id as usize)?);
        Some((world, BlockPos { x, y, z }))
    }

    /// Records `uuid` as the owner of `(world, pos)` if they still have that block open.
    pub(crate) fn record_owner_if_open_uuid(&self, uuid: u128, world: &str, pos: BlockPos) {
        self.record_owner_if_open_at(uuid, world, pos, Instant::now());
    }

    fn record_owner_if_open_at(&self, uuid: u128, world: &str, pos: BlockPos, now: Instant) {
        let Some(expires_at) = now.checked_add(OWNER_TTL) else {
            return;
        };
        let mut state = self.lock();
        let Some(key) = state.key_for_world(world, pos) else {
            return;
        };
        if state.open_blocks.get(&uuid) != Some(&key) {
            return;
        }
        state.block_owners.insert(
            key,
            BlockOwner {
                player_uuid: uuid,
                expires_at,
            },
        );
        self.owner_count
            .store(state.block_owners.len(), Ordering::Relaxed);
    }

    pub(crate) fn touch_owner(&self, world: &str, pos: BlockPos) {
        self.touch_owner_at(world, pos, Instant::now());
    }

    fn touch_owner_at(&self, world: &str, pos: BlockPos, now: Instant) {
        if !self.has_owners() {
            return;
        }
        let Some(expires_at) = now.checked_add(OWNER_TTL) else {
            return;
        };
        let mut state = self.lock();
        let Some(key) = state.key_for_world(world, pos) else {
            return;
        };
        if let Some(owner) = state.block_owners.get_mut(&key) {
            owner.expires_at = expires_at;
        }
    }

    pub(crate) fn clear_owner(&self, world: &str, pos: BlockPos) {
        if !self.has_owners() {
            return;
        }
        let mut state = self.lock();
        let Some(key) = state.key_for_world(world, pos) else {
            return;
        };
        state.block_owners.remove(&key);
        self.owner_count
            .store(state.block_owners.len(), Ordering::Relaxed);
    }

    /// Returns the non-expired owner UUID for the tracked block at `(world, pos)`.
    pub(crate) fn owner_at(&self, world: &World, pos: BlockPos) -> Option<u128> {
        if !self.has_owners() {
            return None;
        }
        self.owner_in_world_at(&world.get_id(), pos, Instant::now())
    }

    fn owner_in_world_at(&self, world: &str, pos: BlockPos, now: Instant) -> Option<u128> {
        if !self.has_owners() {
            return None;
        }
        let state = self.lock();
        let key = state.key_for_world(world, pos)?;
        let owner = state.block_owners.get(&key)?;
        (now < owner.expires_at).then_some(owner.player_uuid)
    }

    /// Returns all non-expired `(world_name, owner_uuid)` candidates for `pos`.
    pub(crate) fn candidates_at(&self, pos: BlockPos) -> Vec<(Arc<str>, u128)> {
        self.candidates_at_time(pos, Instant::now())
    }

    fn candidates_at_time(&self, pos: BlockPos, now: Instant) -> Vec<(Arc<str>, u128)> {
        if !self.has_owners() {
            return Vec::new();
        }
        let state = self.lock();
        let mut results = Vec::new();
        for (world_idx, world_name) in state.world_names.iter().enumerate() {
            let key = (world_idx as u32, pos.x, pos.y, pos.z);
            if let Some(owner) = state.block_owners.get(&key)
                && now < owner.expires_at
            {
                results.push((Arc::clone(world_name), owner.player_uuid));
            }
        }
        results
    }

    fn cleanup_at(&self, now: Instant) {
        if !self.has_owners() {
            return;
        }
        let mut state = self.lock();
        state.block_owners.retain(|_, owner| now < owner.expires_at);
        self.owner_count
            .store(state.block_owners.len(), Ordering::Relaxed);
    }

    fn clear_state(&self) {
        let mut state = self.lock();
        state.world_names.clear();
        state.open_blocks.clear();
        state.block_owners.clear();
        self.open_count.store(0, Ordering::Relaxed);
        self.owner_count.store(0, Ordering::Relaxed);
    }
}

pub(crate) fn schedule_cleanup() {
    let task_id =
        schedule_repeating_task(CLEANUP_INTERVAL_TICKS, CLEANUP_INTERVAL_TICKS, |_| async {
            if !BREWING_STANDS.has_owners() && !FURNACES.has_owners() {
                return;
            }
            let now = Instant::now();
            BREWING_STANDS.cleanup_at(now);
            FURNACES.cleanup_at(now);
        });
    let previous = CLEANUP_TASK
        .lock()
        .expect("block owner cleanup lock")
        .replace(task_id);
    if let Some(previous) = previous {
        cancel_task(previous);
    }
}

pub(crate) fn clear_player_uuid(uuid: u128) {
    BREWING_STANDS.clear_open_uuid(uuid);
    FURNACES.clear_open_uuid(uuid);
}

pub(crate) fn clear() {
    let previous = CLEANUP_TASK
        .lock()
        .expect("block owner cleanup lock")
        .take();
    if let Some(task_id) = previous {
        cancel_task(task_id);
    }
    BREWING_STANDS.clear_state();
    FURNACES.clear_state();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pos(x: i32, y: i32, z: i32) -> BlockPos {
        BlockPos { x, y, z }
    }

    fn pos_tuple(pos: BlockPos) -> (i32, i32, i32) {
        (pos.x, pos.y, pos.z)
    }

    #[test]
    fn tracks_open_and_close_per_player() {
        let tracker = BlockOwnerTracker::new();
        let block = pos(10, 64, -5);

        tracker.record_open_uuid(1, "world", block);
        assert!(tracker.has_open());
        assert_eq!(
            tracker
                .get_open_uuid(1)
                .map(|(w, p)| (w.to_string(), pos_tuple(p))),
            Some(("world".to_owned(), (10, 64, -5)))
        );
        assert!(tracker.get_open_uuid(2).is_none());

        let other = pos(20, 70, 3);
        tracker.record_open_uuid(1, "world_nether", other);
        assert_eq!(
            tracker
                .get_open_uuid(1)
                .map(|(w, p)| (w.to_string(), pos_tuple(p))),
            Some(("world_nether".to_owned(), (20, 70, 3)))
        );

        tracker.clear_open_uuid(1);
        assert!(!tracker.has_open());
        assert!(tracker.get_open_uuid(1).is_none());
    }

    #[test]
    fn overwrites_refreshes_and_expires_block_owners() {
        let tracker = BlockOwnerTracker::new();
        let block = pos(4, 65, 8);
        let start = Instant::now();

        // Recording ownership requires the player to still have that block open.
        tracker.record_owner_if_open_at(100, "world", block, start);
        assert!(!tracker.has_owners());
        assert!(tracker.candidates_at_time(block, start).is_empty());

        tracker.record_open_uuid(100, "world", block);
        tracker.record_owner_if_open_at(100, "world", block, start);
        assert!(tracker.has_owners());
        assert_eq!(
            tracker.candidates_at_time(block, start),
            vec![(Arc::from("world"), 100)]
        );

        // A second player interacting takes ownership.
        tracker.record_open_uuid(200, "world", block);
        tracker.record_owner_if_open_at(200, "world", block, start + Duration::from_secs(10));
        assert_eq!(
            tracker.candidates_at_time(block, start + Duration::from_secs(10)),
            vec![(Arc::from("world"), 200)]
        );

        // Refresh extends expiry when work continues.
        let refresh_time = start + Duration::from_secs(20 * 60);
        tracker.touch_owner_at("world", block, refresh_time);
        assert_eq!(
            tracker.candidates_at_time(block, start + OWNER_TTL + Duration::from_secs(60)),
            vec![(Arc::from("world"), 200)]
        );

        // Expired entries are skipped and pruned by cleanup.
        let expired = refresh_time + OWNER_TTL;
        assert!(tracker.candidates_at_time(block, expired).is_empty());
        tracker.cleanup_at(expired);
        assert!(!tracker.has_owners());
        assert!(tracker.lock().block_owners.is_empty());
    }

    #[test]
    fn isolates_identical_coordinates_across_worlds_and_clears_on_break() {
        let tracker = BlockOwnerTracker::new();
        let shared = pos(0, 64, 0);
        let start = Instant::now();

        tracker.record_open_uuid(1, "world", shared);
        tracker.record_owner_if_open_at(1, "world", shared, start);
        tracker.record_open_uuid(2, "world_nether", shared);
        tracker.record_owner_if_open_at(2, "world_nether", shared, start);

        let mut candidates = tracker.candidates_at_time(shared, start);
        candidates.sort_by(|(a, _), (b, _)| a.cmp(b));
        assert_eq!(
            candidates,
            vec![(Arc::from("world"), 1), (Arc::from("world_nether"), 2)]
        );

        tracker.clear_owner("world", shared);
        assert_eq!(tracker.owner_in_world_at("world", shared, start), None);
        assert_eq!(
            tracker.owner_in_world_at("world_nether", shared, start),
            Some(2)
        );
        assert_eq!(
            tracker.owner_in_world_at("world_nether", shared, start + OWNER_TTL),
            None
        );
        assert_eq!(
            tracker.candidates_at_time(shared, start),
            vec![(Arc::from("world_nether"), 2)]
        );
    }

    #[test]
    #[ignore]
    #[allow(clippy::print_stdout)]
    fn bench_300ccu_block_owner_tracker() {
        use std::hint::black_box;

        let tracker = BlockOwnerTracker::new();
        let start = Instant::now();
        let worlds = ["overworld", "the_nether", "the_end"];
        // 300 CCU players * 10 tracked blocks each = 3,000 active blocks across 3 worlds.
        for i in 0i32..3_000 {
            let uuid = u128::from((i % 300) as u64 + 1);
            let world = worlds[(i as usize) % worlds.len()];
            let p = pos(i * 2, 64, i * 3);
            tracker.record_open_uuid(uuid, world, p);
            tracker.record_owner_if_open_at(uuid, world, p, start);
        }

        let t_cand = Instant::now();
        let mut found = 0usize;
        for i in 0i32..5_000 {
            let idx = i % 3_000;
            let p = pos(idx * 2, 64, idx * 3);
            found += tracker.candidates_at_time(p, start).len();
        }
        black_box(found);
        let cand_elapsed = t_cand.elapsed();

        let t_touch = Instant::now();
        for i in 0i32..50_000 {
            let idx = i % 3_000;
            let world = worlds[(idx as usize) % worlds.len()];
            tracker.touch_owner_at(world, pos(idx * 2, 64, idx * 3), start);
        }
        let touch_elapsed = t_touch.elapsed();

        let t_open = Instant::now();
        let mut open_hits = 0usize;
        for i in 0u128..50_000 {
            if tracker.get_open_uuid((i % 300) + 1).is_some() {
                open_hits += 1;
            }
        }
        black_box(open_hits);
        let open_elapsed = t_open.elapsed();

        let t_cleanup = Instant::now();
        tracker.cleanup_at(start + OWNER_TTL + Duration::from_secs(1));
        black_box(tracker.lock().block_owners.len());
        let cleanup_elapsed = t_cleanup.elapsed();

        println!(
            "[BENCH] block_owner_tracker_3000blocks: 5k_candidates={:?}, 50k_touch={:?}, 50k_get_open={:?}, cleanup_3000={:?}",
            cand_elapsed, touch_elapsed, open_elapsed, cleanup_elapsed
        );
    }
}
