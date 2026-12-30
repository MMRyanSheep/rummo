use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use pumpkin_plugin_api::scheduler::{cancel_task, schedule_repeating_task};

use super::is_bow;
use crate::fast_hash::FxHashMap;

const SHOT_TTL: Duration = Duration::from_secs(30);
const CLEANUP_INTERVAL_TICKS: u64 = 20 * 60 * 5;

static SHOT_COUNT: AtomicUsize = AtomicUsize::new(0);
static CLEANUP_TASK: Mutex<Option<u32>> = Mutex::new(None);
static SHOT_TRACKER: LazyLock<Mutex<ShotTracker>> =
    LazyLock::new(|| Mutex::new(ShotTracker::default()));

#[derive(Clone, Copy, Debug)]
struct RecordedShot {
    force: f32,
    expires_at: Instant,
}

#[derive(Default)]
struct ShotTracker {
    shots: FxHashMap<u128, RecordedShot>,
}

impl ShotTracker {
    fn record_shot_at(&mut self, uuid: u128, weapon_name: &str, force: f32, now: Instant) {
        if !is_bow(weapon_name) || !force.is_finite() || force <= 0.0 {
            // Non-bow shots (e.g. crossbows or custom bows) clear any prior bow force so they award no XP.
            self.shots.remove(&uuid);
            return;
        }
        let Some(expires_at) = now.checked_add(SHOT_TTL) else {
            return;
        };
        self.shots.insert(
            uuid,
            RecordedShot {
                force: force.clamp(0.0, 1.0),
                expires_at,
            },
        );
    }

    fn force_for_at(&self, uuid: u128, now: Instant) -> Option<f32> {
        let shot = self.shots.get(&uuid)?;
        (now < shot.expires_at).then_some(shot.force)
    }

    fn clear_player(&mut self, uuid: u128) {
        self.shots.remove(&uuid);
    }

    fn cleanup(&mut self, now: Instant) {
        self.shots.retain(|_, shot| now < shot.expires_at);
    }

    fn clear(&mut self) {
        self.shots.clear();
    }
}

#[inline]
fn has_shots() -> bool {
    SHOT_COUNT.load(Ordering::Relaxed) > 0
}

pub(crate) fn record_shot_uuid(uuid: u128, weapon_name: &str, force: f32) {
    let now = Instant::now();
    let mut tracker = SHOT_TRACKER.lock().expect("archery shot tracker lock");
    tracker.record_shot_at(uuid, weapon_name, force, now);
    SHOT_COUNT.store(tracker.shots.len(), Ordering::Relaxed);
}

pub(crate) fn force_for_uuid(uuid: u128) -> Option<f32> {
    if !has_shots() {
        return None;
    }
    let now = Instant::now();
    SHOT_TRACKER
        .lock()
        .expect("archery shot tracker lock")
        .force_for_at(uuid, now)
}

pub(crate) fn clear_player_uuid(uuid: u128) {
    if !has_shots() {
        return;
    }
    let mut tracker = SHOT_TRACKER.lock().expect("archery shot tracker lock");
    tracker.clear_player(uuid);
    SHOT_COUNT.store(tracker.shots.len(), Ordering::Relaxed);
}

pub(crate) fn schedule_cleanup() {
    let task_id =
        schedule_repeating_task(CLEANUP_INTERVAL_TICKS, CLEANUP_INTERVAL_TICKS, |_| async {
            if !has_shots() {
                return;
            }
            let now = Instant::now();
            let mut tracker = SHOT_TRACKER.lock().expect("archery shot tracker lock");
            tracker.cleanup(now);
            SHOT_COUNT.store(tracker.shots.len(), Ordering::Relaxed);
        });
    let previous = CLEANUP_TASK
        .lock()
        .expect("archery shot cleanup lock")
        .replace(task_id);
    if let Some(previous) = previous {
        cancel_task(previous);
    }
}

pub(crate) fn clear() {
    let previous = CLEANUP_TASK
        .lock()
        .expect("archery shot cleanup lock")
        .take();
    if let Some(task_id) = previous {
        cancel_task(task_id);
    }
    SHOT_TRACKER
        .lock()
        .expect("archery shot tracker lock")
        .clear();
    SHOT_COUNT.store(0, Ordering::Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_clamps_expires_and_clears_shot_forces() {
        let mut tracker = ShotTracker::default();
        let start = Instant::now();

        assert_eq!(tracker.force_for_at(1, start), None);

        tracker.record_shot_at(1, "minecraft:bow", 0.65, start);
        assert_eq!(tracker.force_for_at(1, start), Some(0.65));

        // Subsequent hits (e.g. Piercing or Multishot) still read the shot force until overwritten or expired.
        assert_eq!(
            tracker.force_for_at(1, start + Duration::from_secs(5)),
            Some(0.65)
        );

        // Forces above 1.0 are clamped to 1.0.
        tracker.record_shot_at(1, "minecraft:bow", 1.5, start + Duration::from_secs(1));
        assert_eq!(
            tracker.force_for_at(1, start + Duration::from_secs(1)),
            Some(1.0)
        );

        // Crossbows, custom weapons, and invalid forces clear any prior bow shot and record nothing.
        tracker.record_shot_at(2, "minecraft:bow", 0.9, start);
        assert_eq!(tracker.force_for_at(2, start), Some(0.9));
        tracker.record_shot_at(2, "minecraft:crossbow", 1.0, start);
        assert_eq!(tracker.force_for_at(2, start), None);

        tracker.record_shot_at(3, "minecraft:bow", 0.8, start);
        tracker.record_shot_at(3, "custom:bow", 1.0, start);
        assert_eq!(tracker.force_for_at(3, start), None);

        tracker.record_shot_at(4, "minecraft:bow", f32::NAN, start);
        assert_eq!(tracker.force_for_at(4, start), None);
        tracker.record_shot_at(5, "minecraft:bow", -0.5, start);
        assert_eq!(tracker.force_for_at(5, start), None);

        // Player clear removes only that player.
        tracker.record_shot_at(6, "minecraft:bow", 0.7, start);
        tracker.clear_player(6);
        assert_eq!(tracker.force_for_at(6, start), None);
        assert_eq!(
            tracker.force_for_at(1, start + Duration::from_secs(2)),
            Some(1.0)
        );

        // Entries expire after SHOT_TTL and are pruned by cleanup.
        let expired = start + Duration::from_secs(1) + SHOT_TTL;
        assert_eq!(tracker.force_for_at(1, expired), None);
        tracker.cleanup(expired);
        assert!(tracker.shots.is_empty());
    }
}
