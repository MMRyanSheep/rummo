use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use pumpkin_plugin_api::scheduler::{cancel_task, schedule_repeating_task};

use crate::fast_hash::FxHashMap;

const PENDING_SHOT_TTL: Duration = Duration::from_secs(2);
const PROJECTILE_TTL: Duration = Duration::from_secs(30);
const CLEANUP_INTERVAL_TICKS: u64 = 20 * 60 * 5;

static PENDING_COUNT: AtomicUsize = AtomicUsize::new(0);
static PROJECTILE_COUNT: AtomicUsize = AtomicUsize::new(0);
static CLEANUP_TASK: Mutex<Option<u32>> = Mutex::new(None);
static SHOT_TRACKER: LazyLock<Mutex<CrossbowShotTracker>> =
    LazyLock::new(|| Mutex::new(CrossbowShotTracker::default()));

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct CrossbowShot {
    pub(crate) launch_pos: (f64, f64, f64),
    pub(crate) world_uuid: u128,
}

#[derive(Clone, Copy, Debug)]
struct PendingShot {
    world_uuid: u128,
    expires_at: Instant,
}

#[derive(Clone, Copy, Debug)]
struct RecordedProjectile {
    shooter_uuid: u128,
    launch_pos: (f64, f64, f64),
    world_uuid: u128,
    expires_at: Instant,
}

#[derive(Default)]
struct CrossbowShotTracker {
    pending: FxHashMap<u128, PendingShot>,
    projectiles: FxHashMap<i32, RecordedProjectile>,
}

fn is_finite_pos(pos: (f64, f64, f64)) -> bool {
    pos.0.is_finite() && pos.1.is_finite() && pos.2.is_finite()
}

impl CrossbowShotTracker {
    fn record_pending_at(&mut self, shooter_uuid: u128, world_uuid: u128, now: Instant) {
        let Some(expires_at) = now.checked_add(PENDING_SHOT_TTL) else {
            return;
        };
        self.pending.insert(
            shooter_uuid,
            PendingShot {
                world_uuid,
                expires_at,
            },
        );
    }

    fn clear_pending(&mut self, shooter_uuid: u128) {
        self.pending.remove(&shooter_uuid);
    }

    fn bind_projectile_at(
        &mut self,
        projectile_id: i32,
        shooter_uuid: u128,
        launch_pos: (f64, f64, f64),
        world_uuid: u128,
        now: Instant,
    ) {
        let Some(pending) = self.pending.get(&shooter_uuid).copied() else {
            return;
        };
        if now >= pending.expires_at {
            self.pending.remove(&shooter_uuid);
            return;
        }
        if pending.world_uuid != world_uuid || !is_finite_pos(launch_pos) {
            return;
        }
        let Some(expires_at) = now.checked_add(PROJECTILE_TTL) else {
            return;
        };
        // Keep `pending` intact so Multishot binds every arrow from the same shot.
        self.projectiles.insert(
            projectile_id,
            RecordedProjectile {
                shooter_uuid,
                launch_pos,
                world_uuid,
                expires_at,
            },
        );
    }

    fn shot_for_projectile_at(
        &self,
        projectile_id: i32,
        shooter_uuid: u128,
        now: Instant,
    ) -> Option<CrossbowShot> {
        let shot = self.projectiles.get(&projectile_id)?;
        (now < shot.expires_at && shot.shooter_uuid == shooter_uuid).then_some(CrossbowShot {
            launch_pos: shot.launch_pos,
            world_uuid: shot.world_uuid,
        })
    }

    fn clear_player(&mut self, shooter_uuid: u128) {
        self.pending.remove(&shooter_uuid);
        self.projectiles
            .retain(|_, shot| shot.shooter_uuid != shooter_uuid);
    }

    fn cleanup(&mut self, now: Instant) {
        self.pending.retain(|_, shot| now < shot.expires_at);
        self.projectiles.retain(|_, shot| now < shot.expires_at);
    }

    fn clear(&mut self) {
        self.pending.clear();
        self.projectiles.clear();
    }
}

fn sync_counts(tracker: &CrossbowShotTracker) {
    PENDING_COUNT.store(tracker.pending.len(), Ordering::Relaxed);
    PROJECTILE_COUNT.store(tracker.projectiles.len(), Ordering::Relaxed);
}

#[inline]
pub(crate) fn has_pending() -> bool {
    PENDING_COUNT.load(Ordering::Relaxed) > 0
}

#[inline]
pub(crate) fn has_projectiles() -> bool {
    PROJECTILE_COUNT.load(Ordering::Relaxed) > 0
}

pub(crate) fn record_pending_uuid(shooter_uuid: u128, world_uuid: u128) {
    let now = Instant::now();
    let mut tracker = SHOT_TRACKER.lock().expect("crossbows shot tracker lock");
    tracker.record_pending_at(shooter_uuid, world_uuid, now);
    sync_counts(&tracker);
}

pub(crate) fn clear_pending_uuid(shooter_uuid: u128) {
    if !has_pending() {
        return;
    }
    let mut tracker = SHOT_TRACKER.lock().expect("crossbows shot tracker lock");
    tracker.clear_pending(shooter_uuid);
    sync_counts(&tracker);
}

pub(crate) fn bind_projectile_uuid(
    projectile_id: i32,
    shooter_uuid: u128,
    launch_pos: (f64, f64, f64),
    world_uuid: u128,
) {
    if !has_pending() {
        return;
    }
    let now = Instant::now();
    let mut tracker = SHOT_TRACKER.lock().expect("crossbows shot tracker lock");
    tracker.bind_projectile_at(projectile_id, shooter_uuid, launch_pos, world_uuid, now);
    sync_counts(&tracker);
}

pub(crate) fn shot_for_projectile(projectile_id: i32, shooter_uuid: u128) -> Option<CrossbowShot> {
    if !has_projectiles() {
        return None;
    }
    let now = Instant::now();
    SHOT_TRACKER
        .lock()
        .expect("crossbows shot tracker lock")
        .shot_for_projectile_at(projectile_id, shooter_uuid, now)
}

pub(crate) fn clear_player_uuid(shooter_uuid: u128) {
    if !has_pending() && !has_projectiles() {
        return;
    }
    let mut tracker = SHOT_TRACKER.lock().expect("crossbows shot tracker lock");
    tracker.clear_player(shooter_uuid);
    sync_counts(&tracker);
}

pub(crate) fn schedule_cleanup() {
    let task_id =
        schedule_repeating_task(CLEANUP_INTERVAL_TICKS, CLEANUP_INTERVAL_TICKS, |_| async {
            if !has_pending() && !has_projectiles() {
                return;
            }
            let now = Instant::now();
            let mut tracker = SHOT_TRACKER.lock().expect("crossbows shot tracker lock");
            tracker.cleanup(now);
            sync_counts(&tracker);
        });
    let previous = CLEANUP_TASK
        .lock()
        .expect("crossbows shot cleanup lock")
        .replace(task_id);
    if let Some(previous) = previous {
        cancel_task(previous);
    }
}

pub(crate) fn clear() {
    let previous = CLEANUP_TASK
        .lock()
        .expect("crossbows shot cleanup lock")
        .take();
    if let Some(task_id) = previous {
        cancel_task(task_id);
    }
    let mut tracker = SHOT_TRACKER.lock().expect("crossbows shot tracker lock");
    tracker.clear();
    sync_counts(&tracker);
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORLD_A: u128 = 0xAA;
    const WORLD_B: u128 = 0xBB;

    #[test]
    fn binds_multishot_piercing_isolates_weapons_and_expires() {
        let mut tracker = CrossbowShotTracker::default();
        let start = Instant::now();
        let pos = (10.5, 64.0, -20.25);

        // Launching without a pending crossbow shoot event binds nothing (e.g. bow arrow).
        tracker.bind_projectile_at(100, 1, pos, WORLD_A, start);
        assert_eq!(tracker.shot_for_projectile_at(100, 1, start), None);

        // Crossbow shot opens pending window; Multishot binds all 3 projectile IDs.
        tracker.record_pending_at(1, WORLD_A, start);
        for projectile_id in [101, 102, 103] {
            tracker.bind_projectile_at(projectile_id, 1, pos, WORLD_A, start);
        }
        let expected = CrossbowShot {
            launch_pos: pos,
            world_uuid: WORLD_A,
        };
        for projectile_id in [101, 102, 103] {
            assert_eq!(
                tracker.shot_for_projectile_at(projectile_id, 1, start),
                Some(expected)
            );
            // Wrong shooter UUID cannot claim the projectile.
            assert_eq!(
                tracker.shot_for_projectile_at(projectile_id, 2, start),
                None
            );
        }

        // Piercing: subsequent hits read the same launch position until TTL expiry.
        assert_eq!(
            tracker.shot_for_projectile_at(101, 1, start + Duration::from_secs(5)),
            Some(expected)
        );

        // Switching to a bow clears pending without removing already-launched crossbow arrows.
        tracker.clear_pending(1);
        tracker.bind_projectile_at(104, 1, pos, WORLD_A, start);
        assert_eq!(tracker.shot_for_projectile_at(104, 1, start), None);
        assert_eq!(
            tracker.shot_for_projectile_at(101, 1, start + Duration::from_secs(1)),
            Some(expected)
        );

        // Cross-world launch or non-finite launch position does not bind.
        tracker.record_pending_at(2, WORLD_A, start);
        tracker.bind_projectile_at(201, 2, pos, WORLD_B, start);
        tracker.bind_projectile_at(202, 2, (f64::NAN, 64.0, 0.0), WORLD_A, start);
        assert_eq!(tracker.shot_for_projectile_at(201, 2, start), None);
        assert_eq!(tracker.shot_for_projectile_at(202, 2, start), None);

        // Expired pending window cannot bind new projectiles.
        let after_pending = start + PENDING_SHOT_TTL;
        tracker.bind_projectile_at(203, 2, pos, WORLD_A, after_pending);
        assert_eq!(tracker.shot_for_projectile_at(203, 2, after_pending), None);
        assert!(!tracker.pending.contains_key(&2));

        // Player clear removes only that player's pending and projectiles.
        tracker.record_pending_at(3, WORLD_A, start);
        tracker.bind_projectile_at(301, 3, pos, WORLD_A, start);
        tracker.clear_player(3);
        assert_eq!(tracker.shot_for_projectile_at(301, 3, start), None);
        assert!(!tracker.pending.contains_key(&3));
        assert_eq!(
            tracker.shot_for_projectile_at(101, 1, start),
            Some(expected)
        );

        // Projectile entries expire after PROJECTILE_TTL and are pruned by cleanup.
        let expired = start + PROJECTILE_TTL;
        assert_eq!(tracker.shot_for_projectile_at(101, 1, expired), None);
        tracker.cleanup(expired);
        assert!(tracker.pending.is_empty());
        assert!(tracker.projectiles.is_empty());
    }
}
