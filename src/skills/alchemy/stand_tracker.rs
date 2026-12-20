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

static OPEN_COUNT: AtomicUsize = AtomicUsize::new(0);
static OWNER_COUNT: AtomicUsize = AtomicUsize::new(0);
static CLEANUP_TASK: Mutex<Option<u32>> = Mutex::new(None);
static STAND_TRACKER: LazyLock<Mutex<BrewingStandTracker>> =
    LazyLock::new(|| Mutex::new(BrewingStandTracker::default()));

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
struct StandKey {
    world_id: u32,
    x: i32,
    y: i32,
    z: i32,
}

#[derive(Clone, Copy, Debug)]
struct StandOwner {
    player_uuid: u128,
    expires_at: Instant,
}

#[derive(Default)]
struct BrewingStandTracker {
    world_ids: FxHashMap<Arc<str>, u32>,
    world_names: Vec<Arc<str>>,
    open_stands: FxHashMap<u128, StandKey>,
    stand_owners: FxHashMap<StandKey, StandOwner>,
}

impl BrewingStandTracker {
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

    fn key_for_existing_world(&self, world: &str, pos: BlockPos) -> Option<StandKey> {
        let &world_id = self.world_ids.get(world)?;
        Some(StandKey {
            world_id,
            x: pos.x,
            y: pos.y,
            z: pos.z,
        })
    }

    fn record_open(&mut self, uuid: u128, world: &str, pos: BlockPos) {
        let key = StandKey {
            world_id: self.intern_world(world),
            x: pos.x,
            y: pos.y,
            z: pos.z,
        };
        self.open_stands.insert(uuid, key);
    }

    fn clear_open(&mut self, uuid: u128) {
        self.open_stands.remove(&uuid);
    }

    fn get_open_stand(&self, uuid: u128) -> Option<(Arc<str>, BlockPos)> {
        let key = self.open_stands.get(&uuid)?;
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
        if self.open_stands.get(&uuid) != Some(&key) {
            return;
        }
        let Some(expires_at) = now.checked_add(OWNER_TTL) else {
            return;
        };
        self.stand_owners.insert(
            key,
            StandOwner {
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
        if let Some(owner) = self.stand_owners.get_mut(&key) {
            owner.expires_at = expires_at;
        }
    }

    fn clear_owner(&mut self, world: &str, pos: BlockPos) {
        let Some(key) = self.key_for_existing_world(world, pos) else {
            return;
        };
        self.stand_owners.remove(&key);
    }

    fn owner_at(&self, world: &str, pos: BlockPos, now: Instant) -> Option<u128> {
        let key = self.key_for_existing_world(world, pos)?;
        let owner = self.stand_owners.get(&key)?;
        (now < owner.expires_at).then_some(owner.player_uuid)
    }

    fn candidates_at(&self, pos: BlockPos, now: Instant) -> Vec<(Arc<str>, u128)> {
        let mut results = Vec::new();
        for (world_idx, world_name) in self.world_names.iter().enumerate() {
            let key = StandKey {
                world_id: world_idx as u32,
                x: pos.x,
                y: pos.y,
                z: pos.z,
            };
            if let Some(owner) = self.stand_owners.get(&key)
                && now < owner.expires_at
            {
                results.push((Arc::clone(world_name), owner.player_uuid));
            }
        }
        results
    }

    fn cleanup(&mut self, now: Instant) {
        self.stand_owners.retain(|_, owner| now < owner.expires_at);
    }

    fn clear(&mut self) {
        self.world_ids.clear();
        self.world_names.clear();
        self.open_stands.clear();
        self.stand_owners.clear();
    }
}

#[inline]
pub(crate) fn has_open_stands() -> bool {
    OPEN_COUNT.load(Ordering::Relaxed) > 0
}

#[inline]
pub(crate) fn has_owners() -> bool {
    OWNER_COUNT.load(Ordering::Relaxed) > 0
}

pub(crate) fn record_open(player: &Player, world: &World, pos: BlockPos) {
    let uuid = player_uuid(player);
    let world_id = world.get_id();
    let mut tracker = STAND_TRACKER.lock().expect("brewing stand tracker lock");
    tracker.record_open(uuid, &world_id, pos);
    OPEN_COUNT.store(tracker.open_stands.len(), Ordering::Relaxed);
}

pub(crate) fn clear_open(player: &Player) {
    if !has_open_stands() {
        return;
    }
    clear_open_uuid(player_uuid(player));
}

pub(crate) fn clear_open_uuid(uuid: u128) {
    if !has_open_stands() {
        return;
    }
    let mut tracker = STAND_TRACKER.lock().expect("brewing stand tracker lock");
    tracker.clear_open(uuid);
    OPEN_COUNT.store(tracker.open_stands.len(), Ordering::Relaxed);
}

pub(crate) fn get_open_stand_uuid(uuid: u128) -> Option<(Arc<str>, BlockPos)> {
    if !has_open_stands() {
        return None;
    }
    STAND_TRACKER
        .lock()
        .expect("brewing stand tracker lock")
        .get_open_stand(uuid)
}

/// Records `player` as the owner of `(world, pos)` if they still have that stand open.
pub(crate) fn record_owner_if_open_uuid(uuid: u128, world: &str, pos: BlockPos) {
    let now = Instant::now();
    let mut tracker = STAND_TRACKER.lock().expect("brewing stand tracker lock");
    tracker.record_owner_if_open_at(uuid, world, pos, now);
    OWNER_COUNT.store(tracker.stand_owners.len(), Ordering::Relaxed);
}

pub(crate) fn touch_owner(world: &str, pos: BlockPos) {
    if !has_owners() {
        return;
    }
    let now = Instant::now();
    STAND_TRACKER
        .lock()
        .expect("brewing stand tracker lock")
        .touch_owner_at(world, pos, now);
}

pub(crate) fn clear_owner(world: &str, pos: BlockPos) {
    if !has_owners() {
        return;
    }
    let mut tracker = STAND_TRACKER.lock().expect("brewing stand tracker lock");
    tracker.clear_owner(world, pos);
    OWNER_COUNT.store(tracker.stand_owners.len(), Ordering::Relaxed);
}

/// Returns the non-expired owner UUID for the brewing stand at `(world, pos)`.
pub(crate) fn owner_at(world: &World, pos: BlockPos) -> Option<u128> {
    if !has_owners() {
        return None;
    }
    let world_id = world.get_id();
    let now = Instant::now();
    STAND_TRACKER
        .lock()
        .expect("brewing stand tracker lock")
        .owner_at(&world_id, pos, now)
}

/// Returns all non-expired `(world_name, owner_uuid)` candidates for `pos`.
pub(crate) fn candidates_at(pos: BlockPos) -> Vec<(Arc<str>, u128)> {
    if !has_owners() {
        return Vec::new();
    }
    let now = Instant::now();
    STAND_TRACKER
        .lock()
        .expect("brewing stand tracker lock")
        .candidates_at(pos, now)
}

pub(crate) fn schedule_cleanup() {
    let task_id =
        schedule_repeating_task(CLEANUP_INTERVAL_TICKS, CLEANUP_INTERVAL_TICKS, |_| async {
            if !has_owners() {
                return;
            }
            let now = Instant::now();
            let mut tracker = STAND_TRACKER.lock().expect("brewing stand tracker lock");
            tracker.cleanup(now);
            OWNER_COUNT.store(tracker.stand_owners.len(), Ordering::Relaxed);
        });
    let previous = CLEANUP_TASK
        .lock()
        .expect("brewing stand cleanup lock")
        .replace(task_id);
    if let Some(previous) = previous {
        cancel_task(previous);
    }
}

pub(crate) fn clear() {
    let previous = CLEANUP_TASK
        .lock()
        .expect("brewing stand cleanup lock")
        .take();
    if let Some(task_id) = previous {
        cancel_task(task_id);
    }
    STAND_TRACKER
        .lock()
        .expect("brewing stand tracker lock")
        .clear();
    OPEN_COUNT.store(0, Ordering::Relaxed);
    OWNER_COUNT.store(0, Ordering::Relaxed);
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
        let mut tracker = BrewingStandTracker::default();
        let stand = pos(10, 64, -5);

        tracker.record_open(1, "world", stand);
        assert_eq!(
            tracker
                .get_open_stand(1)
                .map(|(w, p)| (w.to_string(), pos_tuple(p))),
            Some(("world".to_owned(), (10, 64, -5)))
        );
        assert!(tracker.get_open_stand(2).is_none());

        let other = pos(20, 70, 3);
        tracker.record_open(1, "world_nether", other);
        assert_eq!(
            tracker
                .get_open_stand(1)
                .map(|(w, p)| (w.to_string(), pos_tuple(p))),
            Some(("world_nether".to_owned(), (20, 70, 3)))
        );

        tracker.clear_open(1);
        assert!(tracker.get_open_stand(1).is_none());
    }

    #[test]
    fn overwrites_refreshes_and_expires_stand_owners() {
        let mut tracker = BrewingStandTracker::default();
        let stand = pos(4, 65, 8);
        let start = Instant::now();

        // Recording ownership requires the player to still have that stand open.
        tracker.record_owner_if_open_at(100, "world", stand, start);
        assert!(tracker.candidates_at(stand, start).is_empty());

        tracker.record_open(100, "world", stand);
        tracker.record_owner_if_open_at(100, "world", stand, start);
        assert_eq!(
            tracker.candidates_at(stand, start),
            vec![(Arc::from("world"), 100)]
        );

        // A second player placing an ingredient takes ownership.
        tracker.record_open(200, "world", stand);
        tracker.record_owner_if_open_at(200, "world", stand, start + Duration::from_secs(10));
        assert_eq!(
            tracker.candidates_at(stand, start + Duration::from_secs(10)),
            vec![(Arc::from("world"), 200)]
        );

        // Refresh extends expiry when ingredients remain.
        let refresh_time = start + Duration::from_secs(20 * 60);
        tracker.touch_owner_at("world", stand, refresh_time);
        assert_eq!(
            tracker.candidates_at(stand, start + OWNER_TTL + Duration::from_secs(60)),
            vec![(Arc::from("world"), 200)]
        );

        // Expired entries are skipped and pruned by cleanup.
        let expired = refresh_time + OWNER_TTL;
        assert!(tracker.candidates_at(stand, expired).is_empty());
        tracker.cleanup(expired);
        assert!(tracker.stand_owners.is_empty());
    }

    #[test]
    fn isolates_identical_coordinates_across_worlds_and_clears_on_break() {
        let mut tracker = BrewingStandTracker::default();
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
    fn bench_300ccu_stand_tracker() {
        use std::hint::black_box;

        let mut tracker = BrewingStandTracker::default();
        let start = Instant::now();
        let worlds = ["overworld", "the_nether", "the_end"];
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

        let t_open = Instant::now();
        let mut open_hits = 0usize;
        for i in 0u128..50_000 {
            if tracker.get_open_stand((i % 300) + 1).is_some() {
                open_hits += 1;
            }
        }
        black_box(open_hits);
        let open_elapsed = t_open.elapsed();

        println!(
            "[BENCH] stand_tracker_3000stands: 5k_candidates={:?}, 50k_get_open={:?}",
            cand_elapsed, open_elapsed
        );
    }
}
