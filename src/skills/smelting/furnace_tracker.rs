use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use pumpkin_plugin_api::common::BlockPos;
use pumpkin_plugin_api::scheduler::{cancel_task, schedule_repeating_task};
use pumpkin_plugin_api::{Player, World};

use crate::fast_hash::FxHashMap;
use crate::skills::skill_manager::player_uuid;

const OWNER_TTL: Duration = Duration::from_secs(30 * 60);
const PENDING_EXTRACT_TTL: Duration = Duration::from_millis(100);
const CLEANUP_INTERVAL_TICKS: u64 = 20 * 60 * 5;

static OPEN_COUNT: AtomicUsize = AtomicUsize::new(0);
static OWNER_COUNT: AtomicUsize = AtomicUsize::new(0);
static PENDING_EXTRACT_COUNT: AtomicUsize = AtomicUsize::new(0);
static CLEANUP_TASK: Mutex<Option<u32>> = Mutex::new(None);
static FURNACE_TRACKER: LazyLock<Mutex<FurnaceTracker>> =
    LazyLock::new(|| Mutex::new(FurnaceTracker::default()));

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
struct FurnaceKey {
    world_id: u32,
    x: i32,
    y: i32,
    z: i32,
}

#[derive(Clone, Copy, Debug)]
struct FurnaceOwner {
    player_uuid: u128,
    expires_at: Instant,
}

#[derive(Clone, Copy, Debug)]
struct PendingExtract {
    entity_id: u32,
    expires_at: Instant,
}

#[derive(Default)]
struct FurnaceTracker {
    world_ids: FxHashMap<Arc<str>, u32>,
    world_names: Vec<Arc<str>>,
    open_furnaces: FxHashMap<u128, FurnaceKey>,
    furnace_owners: FxHashMap<FurnaceKey, FurnaceOwner>,
    pending_extracts: FxHashMap<u128, PendingExtract>,
}

impl FurnaceTracker {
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

    fn key_for_existing_world(&self, world: &str, pos: BlockPos) -> Option<FurnaceKey> {
        let &world_id = self.world_ids.get(world)?;
        Some(FurnaceKey {
            world_id,
            x: pos.x,
            y: pos.y,
            z: pos.z,
        })
    }

    fn record_open(&mut self, uuid: u128, world: &str, pos: BlockPos) {
        let key = FurnaceKey {
            world_id: self.intern_world(world),
            x: pos.x,
            y: pos.y,
            z: pos.z,
        };
        self.open_furnaces.insert(uuid, key);
    }

    fn clear_open(&mut self, uuid: u128) {
        self.open_furnaces.remove(&uuid);
    }

    fn get_open_furnace(&self, uuid: u128) -> Option<(Arc<str>, BlockPos)> {
        let key = self.open_furnaces.get(&uuid)?;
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
        if self.open_furnaces.get(&uuid) != Some(&key) {
            return;
        }
        let Some(expires_at) = now.checked_add(OWNER_TTL) else {
            return;
        };
        self.furnace_owners.insert(
            key,
            FurnaceOwner {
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
        if let Some(owner) = self.furnace_owners.get_mut(&key) {
            owner.expires_at = expires_at;
        }
    }

    fn clear_owner(&mut self, world: &str, pos: BlockPos) {
        let Some(key) = self.key_for_existing_world(world, pos) else {
            return;
        };
        self.furnace_owners.remove(&key);
    }

    fn candidates_at(&self, pos: BlockPos, now: Instant) -> Vec<(Arc<str>, u128)> {
        let mut results = Vec::new();
        for (world_idx, world_name) in self.world_names.iter().enumerate() {
            let key = FurnaceKey {
                world_id: world_idx as u32,
                x: pos.x,
                y: pos.y,
                z: pos.z,
            };
            if let Some(owner) = self.furnace_owners.get(&key)
                && now < owner.expires_at
            {
                results.push((Arc::clone(world_name), owner.player_uuid));
            }
        }
        results
    }

    fn mark_pending_extract(&mut self, uuid: u128, entity_id: u32, now: Instant) {
        let Some(expires_at) = now.checked_add(PENDING_EXTRACT_TTL) else {
            return;
        };
        self.pending_extracts.insert(
            uuid,
            PendingExtract {
                entity_id,
                expires_at,
            },
        );
    }

    fn take_pending_extract(&mut self, uuid: u128, entity_id: u32, now: Instant) -> bool {
        let Some(pending) = self.pending_extracts.remove(&uuid) else {
            return false;
        };
        pending.entity_id == entity_id && now <= pending.expires_at
    }

    fn clear_pending_extract(&mut self, uuid: u128) {
        self.pending_extracts.remove(&uuid);
    }

    fn cleanup(&mut self, now: Instant) {
        self.furnace_owners
            .retain(|_, owner| now < owner.expires_at);
        self.pending_extracts
            .retain(|_, pending| now <= pending.expires_at);
    }

    fn clear(&mut self) {
        self.world_ids.clear();
        self.world_names.clear();
        self.open_furnaces.clear();
        self.furnace_owners.clear();
        self.pending_extracts.clear();
    }
}

#[inline]
pub(crate) fn has_open_furnaces() -> bool {
    OPEN_COUNT.load(Ordering::Relaxed) > 0
}

#[inline]
pub(crate) fn has_owners() -> bool {
    OWNER_COUNT.load(Ordering::Relaxed) > 0
}

#[inline]
pub(crate) fn has_pending_extracts() -> bool {
    PENDING_EXTRACT_COUNT.load(Ordering::Relaxed) > 0
}

pub(crate) fn record_open(player: &Player, world: &World, pos: BlockPos) {
    let uuid = player_uuid(player);
    let world_id = world.get_id();
    let mut tracker = FURNACE_TRACKER.lock().expect("furnace tracker lock");
    tracker.record_open(uuid, &world_id, pos);
    OPEN_COUNT.store(tracker.open_furnaces.len(), Ordering::Relaxed);
}

pub(crate) fn clear_open(player: &Player) {
    if !has_open_furnaces() {
        return;
    }
    clear_open_uuid(player_uuid(player));
}

pub(crate) fn clear_open_uuid(uuid: u128) {
    if !has_open_furnaces() {
        return;
    }
    let mut tracker = FURNACE_TRACKER.lock().expect("furnace tracker lock");
    tracker.clear_open(uuid);
    OPEN_COUNT.store(tracker.open_furnaces.len(), Ordering::Relaxed);
}

pub(crate) fn get_open_furnace_uuid(uuid: u128) -> Option<(Arc<str>, BlockPos)> {
    if !has_open_furnaces() {
        return None;
    }
    FURNACE_TRACKER
        .lock()
        .expect("furnace tracker lock")
        .get_open_furnace(uuid)
}

/// Records `uuid` as the owner of `(world, pos)` if they still have that furnace open.
pub(crate) fn record_owner_if_open_uuid(uuid: u128, world: &str, pos: BlockPos) {
    let now = Instant::now();
    let mut tracker = FURNACE_TRACKER.lock().expect("furnace tracker lock");
    tracker.record_owner_if_open_at(uuid, world, pos, now);
    OWNER_COUNT.store(tracker.furnace_owners.len(), Ordering::Relaxed);
}

pub(crate) fn touch_owner(world: &str, pos: BlockPos) {
    if !has_owners() {
        return;
    }
    let now = Instant::now();
    FURNACE_TRACKER
        .lock()
        .expect("furnace tracker lock")
        .touch_owner_at(world, pos, now);
}

pub(crate) fn clear_owner(world: &str, pos: BlockPos) {
    if !has_owners() {
        return;
    }
    let mut tracker = FURNACE_TRACKER.lock().expect("furnace tracker lock");
    tracker.clear_owner(world, pos);
    OWNER_COUNT.store(tracker.furnace_owners.len(), Ordering::Relaxed);
}

/// Returns all non-expired `(world_name, owner_uuid)` candidates for `pos`.
pub(crate) fn candidates_at(pos: BlockPos) -> Vec<(Arc<str>, u128)> {
    if !has_owners() {
        return Vec::new();
    }
    let now = Instant::now();
    FURNACE_TRACKER
        .lock()
        .expect("furnace tracker lock")
        .candidates_at(pos, now)
}

pub(crate) fn mark_pending_extract(player: &Player) {
    let uuid = player_uuid(player);
    let entity_id = player.as_entity().get_id();
    let now = Instant::now();
    let mut tracker = FURNACE_TRACKER.lock().expect("furnace tracker lock");
    tracker.mark_pending_extract(uuid, entity_id, now);
    PENDING_EXTRACT_COUNT.store(tracker.pending_extracts.len(), Ordering::Relaxed);
}

pub(crate) fn take_pending_extract(player: &Player) -> bool {
    if !has_pending_extracts() {
        return false;
    }
    let uuid = player_uuid(player);
    let entity_id = player.as_entity().get_id();
    let now = Instant::now();
    let mut tracker = FURNACE_TRACKER.lock().expect("furnace tracker lock");
    let matched = tracker.take_pending_extract(uuid, entity_id, now);
    PENDING_EXTRACT_COUNT.store(tracker.pending_extracts.len(), Ordering::Relaxed);
    matched
}

pub(crate) fn clear_pending_extract(player: &Player) {
    if !has_pending_extracts() {
        return;
    }
    clear_pending_extract_uuid(player_uuid(player));
}

pub(crate) fn clear_pending_extract_uuid(uuid: u128) {
    if !has_pending_extracts() {
        return;
    }
    let mut tracker = FURNACE_TRACKER.lock().expect("furnace tracker lock");
    tracker.clear_pending_extract(uuid);
    PENDING_EXTRACT_COUNT.store(tracker.pending_extracts.len(), Ordering::Relaxed);
}

pub(crate) fn schedule_cleanup() {
    let task_id =
        schedule_repeating_task(CLEANUP_INTERVAL_TICKS, CLEANUP_INTERVAL_TICKS, |_| async {
            if !has_owners() && !has_pending_extracts() {
                return;
            }
            let now = Instant::now();
            let mut tracker = FURNACE_TRACKER.lock().expect("furnace tracker lock");
            tracker.cleanup(now);
            OWNER_COUNT.store(tracker.furnace_owners.len(), Ordering::Relaxed);
            PENDING_EXTRACT_COUNT.store(tracker.pending_extracts.len(), Ordering::Relaxed);
        });
    let previous = CLEANUP_TASK
        .lock()
        .expect("furnace cleanup lock")
        .replace(task_id);
    if let Some(previous) = previous {
        cancel_task(previous);
    }
}

pub(crate) fn clear() {
    let previous = CLEANUP_TASK.lock().expect("furnace cleanup lock").take();
    if let Some(task_id) = previous {
        cancel_task(task_id);
    }
    FURNACE_TRACKER
        .lock()
        .expect("furnace tracker lock")
        .clear();
    OPEN_COUNT.store(0, Ordering::Relaxed);
    OWNER_COUNT.store(0, Ordering::Relaxed);
    PENDING_EXTRACT_COUNT.store(0, Ordering::Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pos(x: i32, y: i32, z: i32) -> BlockPos {
        BlockPos { x, y, z }
    }

    #[test]
    fn tracks_open_and_owners_across_worlds_and_expiry() {
        let mut tracker = FurnaceTracker::default();
        let shared = pos(4, 65, 8);
        let start = Instant::now();

        // Recording ownership requires the furnace to still be open for that player.
        tracker.record_owner_if_open_at(1, "world", shared, start);
        assert!(tracker.candidates_at(shared, start).is_empty());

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

        // Refresh extends expiry; breaking clears only that world.
        let refreshed = start + Duration::from_secs(20 * 60);
        tracker.touch_owner_at("world", shared, refreshed);
        tracker.clear_owner("world_nether", shared);
        assert_eq!(
            tracker.candidates_at(shared, start + OWNER_TTL + Duration::from_secs(60)),
            vec![(Arc::from("world"), 1)]
        );

        let expired = refreshed + OWNER_TTL;
        assert!(tracker.candidates_at(shared, expired).is_empty());
        tracker.cleanup(expired);
        assert!(tracker.furnace_owners.is_empty());
    }

    #[test]
    fn consumes_valid_pending_extract_and_rejects_expired_or_reconnected_sessions() {
        let mut tracker = FurnaceTracker::default();
        let start = Instant::now();

        tracker.mark_pending_extract(10, 42, start);
        assert!(tracker.take_pending_extract(10, 42, start + Duration::from_millis(5)));
        // Consumed once.
        assert!(!tracker.take_pending_extract(10, 42, start + Duration::from_millis(6)));

        // Reconnected player has a new entity ID -> rejected.
        tracker.mark_pending_extract(10, 42, start);
        assert!(!tracker.take_pending_extract(10, 43, start + Duration::from_millis(5)));

        // Expired entry -> rejected and pruned by cleanup.
        tracker.mark_pending_extract(10, 42, start);
        let expired = start + PENDING_EXTRACT_TTL + Duration::from_millis(1);
        tracker.cleanup(expired);
        assert!(tracker.pending_extracts.is_empty());
        assert!(!tracker.take_pending_extract(10, 42, expired));
    }

    #[test]
    #[ignore]
    #[allow(clippy::print_stdout)]
    fn bench_300ccu_furnace_tracker() {
        use std::hint::black_box;

        let mut tracker = FurnaceTracker::default();
        let start = Instant::now();
        let worlds = ["overworld", "the_nether", "the_end"];
        // 300 CCU players * 10 furnaces each = 3,000 active furnaces across 3 worlds.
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
            if tracker.get_open_furnace((i % 300) + 1).is_some() {
                open_hits += 1;
            }
        }
        black_box(open_hits);
        let open_elapsed = t_open.elapsed();

        let t_extract = Instant::now();
        let mut extracts = 0usize;
        for i in 0u32..50_000 {
            let uuid = u128::from((i % 300) + 1);
            let entity_id = (i % 300) + 1000;
            tracker.mark_pending_extract(uuid, entity_id, start);
            if tracker.take_pending_extract(uuid, entity_id, start + Duration::from_millis(2)) {
                extracts += 1;
            }
        }
        black_box(extracts);
        let extract_elapsed = t_extract.elapsed();

        let t_cleanup = Instant::now();
        tracker.cleanup(start + OWNER_TTL + Duration::from_secs(1));
        black_box(tracker.furnace_owners.len());
        let cleanup_elapsed = t_cleanup.elapsed();

        println!(
            "[BENCH] furnace_tracker_3000furnaces: 5k_candidates={:?}, 50k_touch={:?}, 50k_get_open={:?}, 50k_pending_extract={:?}, cleanup_3000={:?}",
            cand_elapsed, touch_elapsed, open_elapsed, extract_elapsed, cleanup_elapsed
        );
    }
}
