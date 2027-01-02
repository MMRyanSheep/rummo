use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use pumpkin_plugin_api::common::BlockPos;
use pumpkin_plugin_api::scheduler::{cancel_task, schedule_repeating_task};
use pumpkin_plugin_api::{Player, World};

use crate::fast_hash::FxHashMap;
use crate::skills::skill_manager::player_uuid;

const OWNER_TTL: Duration = Duration::from_secs(30 * 60);
const CLEANUP_INTERVAL_TICKS: u64 = 20 * 60 * 5;

static CLEANUP_TASK: Mutex<Option<u32>> = Mutex::new(None);
pub(crate) static BREWING_STANDS: BlockOwnerTracker =
    BlockOwnerTracker::new("brewing stand tracker lock");
pub(crate) static FURNACES: BlockOwnerTracker = BlockOwnerTracker::new("furnace tracker lock");

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
struct BlockKey {
    world_id: u32,
    x: i32,
    y: i32,
    z: i32,
}

#[derive(Clone, Copy, Debug)]
struct BlockOwner {
    player_uuid: u128,
    expires_at: Instant,
}

#[derive(Default)]
struct BlockOwnerMap {
    world_ids: FxHashMap<Arc<str>, u32>,
    world_names: Vec<Arc<str>>,
    open_blocks: FxHashMap<u128, BlockKey>,
    block_owners: FxHashMap<BlockKey, BlockOwner>,
}

impl BlockOwnerMap {
    fn intern_world(&mut self, world: &str) -> u32 {
        if let Some(&id) = self.world_ids.get(world) {
            return id;
        }
        let id = self.world_names.len() as u32;
        let interned: Arc<str> = Arc::from(world);
        self.world_names.push(Arc::clone(&interned));
        self.world_ids.insert(interned, id);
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

    fn record_open(&mut self, uuid: u128, world: &str, pos: BlockPos) {
        let key = BlockKey {
            world_id: self.intern_world(world),
            x: pos.x,
            y: pos.y,
            z: pos.z,
        };
        self.open_blocks.insert(uuid, key);
    }

    fn clear_open(&mut self, uuid: u128) {
        self.open_blocks.remove(&uuid);
    }

    fn get_open(&self, uuid: u128) -> Option<(Arc<str>, BlockPos)> {
        let key = self.open_blocks.get(&uuid)?;
        let world = Arc::clone(self.world_names.get(key.world_id as usize)?);
        Some((
            world,
            BlockPos {
                x: key.x,
                y: key.y,
                z: key.z,
            },
        ))
    }

    fn record_owner_if_open_at(&mut self, uuid: u128, world: &str, pos: BlockPos, now: Instant) {
        let Some(key) = self.key_for_existing_world(world, pos) else {
            return;
        };
        if self.open_blocks.get(&uuid) != Some(&key) {
            return;
        }
        let Some(expires_at) = now.checked_add(OWNER_TTL) else {
            return;
        };
        self.block_owners.insert(
            key,
            BlockOwner {
                player_uuid: uuid,
                expires_at,
            },
        );
    }

    fn touch_owner_at(&mut self, world: &str, pos: BlockPos, now: Instant) {
        let Some(expires_at) = now.checked_add(OWNER_TTL) else {
            return;
        };
        let Some(key) = self.key_for_existing_world(world, pos) else {
            return;
        };
        if let Some(owner) = self.block_owners.get_mut(&key) {
            owner.expires_at = expires_at;
        }
    }

    fn clear_owner(&mut self, world: &str, pos: BlockPos) {
        let Some(key) = self.key_for_existing_world(world, pos) else {
            return;
        };
        self.block_owners.remove(&key);
    }

    fn owner_at(&self, world: &str, pos: BlockPos, now: Instant) -> Option<u128> {
        let key = self.key_for_existing_world(world, pos)?;
        let owner = self.block_owners.get(&key)?;
        (now < owner.expires_at).then_some(owner.player_uuid)
    }

    fn candidates_at(&self, pos: BlockPos, now: Instant) -> Vec<(Arc<str>, u128)> {
        let mut results = Vec::new();
        for (world_idx, world_name) in self.world_names.iter().enumerate() {
            let key = BlockKey {
                world_id: world_idx as u32,
                x: pos.x,
                y: pos.y,
                z: pos.z,
            };
            if let Some(owner) = self.block_owners.get(&key)
                && now < owner.expires_at
            {
                results.push((Arc::clone(world_name), owner.player_uuid));
            }
        }
        results
    }

    fn cleanup(&mut self, now: Instant) {
        self.block_owners.retain(|_, owner| now < owner.expires_at);
    }

    fn clear(&mut self) {
        self.world_ids.clear();
        self.world_names.clear();
        self.open_blocks.clear();
        self.block_owners.clear();
    }
}

fn new_map() -> Mutex<BlockOwnerMap> {
    Mutex::new(BlockOwnerMap::default())
}

/// Process-global tracker pairing currently open container blocks with TTL-scoped block owners.
pub(crate) struct BlockOwnerTracker {
    tracker_lock_msg: &'static str,
    open_count: AtomicUsize,
    owner_count: AtomicUsize,
    inner: LazyLock<Mutex<BlockOwnerMap>>,
}

impl BlockOwnerTracker {
    const fn new(tracker_lock_msg: &'static str) -> Self {
        Self {
            tracker_lock_msg,
            open_count: AtomicUsize::new(0),
            owner_count: AtomicUsize::new(0),
            inner: LazyLock::new(new_map),
        }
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
        let uuid = player_uuid(player);
        let world_id = world.get_id();
        let mut tracker = self.inner.lock().expect(self.tracker_lock_msg);
        tracker.record_open(uuid, &world_id, pos);
        self.open_count
            .store(tracker.open_blocks.len(), Ordering::Relaxed);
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
        let mut tracker = self.inner.lock().expect(self.tracker_lock_msg);
        tracker.clear_open(uuid);
        self.open_count
            .store(tracker.open_blocks.len(), Ordering::Relaxed);
    }

    pub(crate) fn get_open_uuid(&self, uuid: u128) -> Option<(Arc<str>, BlockPos)> {
        if !self.has_open() {
            return None;
        }
        self.inner
            .lock()
            .expect(self.tracker_lock_msg)
            .get_open(uuid)
    }

    /// Records `uuid` as the owner of `(world, pos)` if they still have that block open.
    pub(crate) fn record_owner_if_open_uuid(&self, uuid: u128, world: &str, pos: BlockPos) {
        let now = Instant::now();
        let mut tracker = self.inner.lock().expect(self.tracker_lock_msg);
        tracker.record_owner_if_open_at(uuid, world, pos, now);
        self.owner_count
            .store(tracker.block_owners.len(), Ordering::Relaxed);
    }

    pub(crate) fn touch_owner(&self, world: &str, pos: BlockPos) {
        if !self.has_owners() {
            return;
        }
        let now = Instant::now();
        self.inner
            .lock()
            .expect(self.tracker_lock_msg)
            .touch_owner_at(world, pos, now);
    }

    pub(crate) fn clear_owner(&self, world: &str, pos: BlockPos) {
        if !self.has_owners() {
            return;
        }
        let mut tracker = self.inner.lock().expect(self.tracker_lock_msg);
        tracker.clear_owner(world, pos);
        self.owner_count
            .store(tracker.block_owners.len(), Ordering::Relaxed);
    }

    /// Returns the non-expired owner UUID for the tracked block at `(world, pos)`.
    pub(crate) fn owner_at(&self, world: &World, pos: BlockPos) -> Option<u128> {
        if !self.has_owners() {
            return None;
        }
        let world_id = world.get_id();
        let now = Instant::now();
        self.inner
            .lock()
            .expect(self.tracker_lock_msg)
            .owner_at(&world_id, pos, now)
    }

    /// Returns all non-expired `(world_name, owner_uuid)` candidates for `pos`.
    pub(crate) fn candidates_at(&self, pos: BlockPos) -> Vec<(Arc<str>, u128)> {
        if !self.has_owners() {
            return Vec::new();
        }
        let now = Instant::now();
        self.inner
            .lock()
            .expect(self.tracker_lock_msg)
            .candidates_at(pos, now)
    }

    fn cleanup_now(&self, now: Instant) {
        if !self.has_owners() {
            return;
        }
        let mut tracker = self.inner.lock().expect(self.tracker_lock_msg);
        tracker.cleanup(now);
        self.owner_count
            .store(tracker.block_owners.len(), Ordering::Relaxed);
    }

    fn clear_state(&self) {
        self.inner.lock().expect(self.tracker_lock_msg).clear();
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
            BREWING_STANDS.cleanup_now(now);
            FURNACES.cleanup_now(now);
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
        let mut tracker = BlockOwnerMap::default();
        let block = pos(10, 64, -5);

        tracker.record_open(1, "world", block);
        assert_eq!(
            tracker
                .get_open(1)
                .map(|(w, p)| (w.to_string(), pos_tuple(p))),
            Some(("world".to_owned(), (10, 64, -5)))
        );
        assert!(tracker.get_open(2).is_none());

        let other = pos(20, 70, 3);
        tracker.record_open(1, "world_nether", other);
        assert_eq!(
            tracker
                .get_open(1)
                .map(|(w, p)| (w.to_string(), pos_tuple(p))),
            Some(("world_nether".to_owned(), (20, 70, 3)))
        );

        tracker.clear_open(1);
        assert!(tracker.get_open(1).is_none());
    }

    #[test]
    fn overwrites_refreshes_and_expires_block_owners() {
        let mut tracker = BlockOwnerMap::default();
        let block = pos(4, 65, 8);
        let start = Instant::now();

        // Recording ownership requires the player to still have that block open.
        tracker.record_owner_if_open_at(100, "world", block, start);
        assert!(tracker.candidates_at(block, start).is_empty());

        tracker.record_open(100, "world", block);
        tracker.record_owner_if_open_at(100, "world", block, start);
        assert_eq!(
            tracker.candidates_at(block, start),
            vec![(Arc::from("world"), 100)]
        );

        // A second player interacting takes ownership.
        tracker.record_open(200, "world", block);
        tracker.record_owner_if_open_at(200, "world", block, start + Duration::from_secs(10));
        assert_eq!(
            tracker.candidates_at(block, start + Duration::from_secs(10)),
            vec![(Arc::from("world"), 200)]
        );

        // Refresh extends expiry when work continues.
        let refresh_time = start + Duration::from_secs(20 * 60);
        tracker.touch_owner_at("world", block, refresh_time);
        assert_eq!(
            tracker.candidates_at(block, start + OWNER_TTL + Duration::from_secs(60)),
            vec![(Arc::from("world"), 200)]
        );

        // Expired entries are skipped and pruned by cleanup.
        let expired = refresh_time + OWNER_TTL;
        assert!(tracker.candidates_at(block, expired).is_empty());
        tracker.cleanup(expired);
        assert!(tracker.block_owners.is_empty());
    }

    #[test]
    fn isolates_identical_coordinates_across_worlds_and_clears_on_break() {
        let mut tracker = BlockOwnerMap::default();
        let shared = pos(0, 64, 0);
        let start = Instant::now();

        tracker.record_open(1, "world", shared);
        tracker.record_owner_if_open_at(1, "world", shared, start);
        tracker.record_open(2, "world_nether", shared);
        tracker.record_owner_if_open_at(2, "world_nether", shared, start);

        let mut candidates = tracker.candidates_at(shared, start);
        candidates.sort_by(|(a, _), (b, _)| a.cmp(b));
        assert_eq!(
            candidates,
            vec![(Arc::from("world"), 1), (Arc::from("world_nether"), 2)]
        );

        tracker.clear_owner("world", shared);
        assert_eq!(tracker.owner_at("world", shared, start), None);
        assert_eq!(tracker.owner_at("world_nether", shared, start), Some(2));
        assert_eq!(
            tracker.owner_at("world_nether", shared, start + OWNER_TTL),
            None
        );
        assert_eq!(
            tracker.candidates_at(shared, start),
            vec![(Arc::from("world_nether"), 2)]
        );
    }

    #[test]
    #[ignore]
    #[allow(clippy::print_stdout)]
    fn bench_300ccu_block_owner_tracker() {
        use std::hint::black_box;

        let mut tracker = BlockOwnerMap::default();
        let start = Instant::now();
        let worlds = ["overworld", "the_nether", "the_end"];
        // 300 CCU players * 10 tracked blocks each = 3,000 active blocks across 3 worlds.
        for i in 0i32..3_000 {
            let uuid = u128::from((i % 300) as u64 + 1);
            let world = worlds[(i as usize) % worlds.len()];
            let p = pos(i * 2, 64, i * 3);
            tracker.record_open(uuid, world, p);
            tracker.record_owner_if_open_at(uuid, world, p, start);
        }

        let t_cand = Instant::now();
        let mut found = 0usize;
        for i in 0i32..5_000 {
            let idx = i % 3_000;
            let p = pos(idx * 2, 64, idx * 3);
            found += tracker.candidates_at(p, start).len();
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
            if tracker.get_open((i % 300) + 1).is_some() {
                open_hits += 1;
            }
        }
        black_box(open_hits);
        let open_elapsed = t_open.elapsed();

        let t_cleanup = Instant::now();
        tracker.cleanup(start + OWNER_TTL + Duration::from_secs(1));
        black_box(tracker.block_owners.len());
        let cleanup_elapsed = t_cleanup.elapsed();

        println!(
            "[BENCH] block_owner_tracker_3000blocks: 5k_candidates={:?}, 50k_touch={:?}, 50k_get_open={:?}, cleanup_3000={:?}",
            cand_elapsed, touch_elapsed, open_elapsed, cleanup_elapsed
        );
    }
}
