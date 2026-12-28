use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use pumpkin_plugin_api::scheduler::{cancel_task, schedule_repeating_task};

use super::ability_manager::AbilityId;
use crate::fast_hash::FxHashMap;

type Uuid = u128;

const CLEANUP_INTERVAL_TICKS: u64 = 20 * 60;

static CLEANUP_TASK: Mutex<Option<u32>> = Mutex::new(None);
pub(super) static COOLDOWNS: LazyLock<Mutex<CooldownManager>> =
    LazyLock::new(|| Mutex::new(CooldownManager::default()));

#[derive(Default)]
pub struct CooldownManager {
    cooldowns: FxHashMap<Uuid, [Option<Instant>; AbilityId::COUNT]>,
}

impl CooldownManager {
    pub(crate) fn schedule_cleanup() {
        let task_id =
            schedule_repeating_task(CLEANUP_INTERVAL_TICKS, CLEANUP_INTERVAL_TICKS, |_| async {
                let now = Instant::now();
                COOLDOWNS
                    .lock()
                    .expect("cooldown manager lock")
                    .remove_expired(now);
            });
        let previous = CLEANUP_TASK
            .lock()
            .expect("cooldown cleanup lock")
            .replace(task_id);
        if let Some(previous) = previous {
            cancel_task(previous);
        }
    }

    pub(crate) fn clear() {
        let previous = CLEANUP_TASK.lock().expect("cooldown cleanup lock").take();
        if let Some(task_id) = previous {
            cancel_task(task_id);
        }
        COOLDOWNS
            .lock()
            .expect("cooldown manager lock")
            .cooldowns
            .clear();
    }

    fn remove_expired(&mut self, now: Instant) {
        self.cooldowns.retain(|_, slots| {
            let mut any_live = false;
            for slot in slots.iter_mut() {
                if slot.is_some_and(|end| end > now) {
                    any_live = true;
                } else {
                    *slot = None;
                }
            }
            any_live
        });
    }

    /// Starts a cooldown when ready or returns the remaining wait.
    pub(crate) fn start_cooldown(
        player_id: Uuid,
        ability_id: AbilityId,
        duration: Duration,
    ) -> Result<Option<Duration>, &'static str> {
        let now = Instant::now();
        COOLDOWNS
            .lock()
            .expect("cooldown manager lock")
            .start_if_ready(player_id, ability_id, duration, now)
    }

    fn start_if_ready(
        &mut self,
        player_id: Uuid,
        ability_id: AbilityId,
        duration: Duration,
        now: Instant,
    ) -> Result<Option<Duration>, &'static str> {
        let remaining = self.remaining(player_id, ability_id, now);
        if !remaining.is_zero() {
            return Ok(Some(remaining));
        }

        let end = now
            .checked_add(duration)
            .ok_or("Cooldown duration is too large")?;
        self.cooldowns
            .entry(player_id)
            .or_insert([None; AbilityId::COUNT])[ability_id.index()] = Some(end);
        Ok(None)
    }

    fn remaining(&self, player_id: Uuid, ability_id: AbilityId, now: Instant) -> Duration {
        self.cooldowns
            .get(&player_id)
            .and_then(|slots| slots[ability_id.index()])
            .map_or(Duration::ZERO, |end| end.saturating_duration_since(now))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::abilities::ability_registry::AbilityRegistry;

    #[test]
    fn cooldown_is_clamped_to_the_configured_minimum() {
        let registry: AbilityRegistry =
            toml::from_str(include_str!("../../config/abilities.toml")).unwrap();
        let definition = registry.get(AbilityId::SuperBreaker).unwrap();

        for (level, seconds) in [(10, 111), (50, 75), (100, 30), (101, 30), (u32::MAX, 30)] {
            assert_eq!(
                definition.cooldown_at_level(level),
                Duration::from_secs(seconds)
            );
        }
    }

    #[test]
    fn tracks_cooldowns_by_player() {
        let mut manager = CooldownManager::default();
        let ability_id = AbilityId::SuperBreaker;
        let now = Instant::now();
        let duration = Duration::from_secs(30);
        assert_eq!(manager.remaining(1, ability_id, now), Duration::ZERO);

        assert_eq!(
            manager.start_if_ready(1, ability_id, duration, now),
            Ok(None)
        );

        assert_eq!(manager.remaining(1, ability_id, now), duration);
        assert_eq!(manager.remaining(2, ability_id, now), Duration::ZERO);
    }

    #[test]
    fn cleanup_keeps_unexpired_cooldowns() {
        let mut manager = CooldownManager::default();
        let now = Instant::now();
        let short = Duration::from_secs(5);
        let long = Duration::from_secs(10);
        manager
            .start_if_ready(1, AbilityId::SuperBreaker, short, now)
            .unwrap();
        manager
            .start_if_ready(2, AbilityId::SuperBreaker, short, now)
            .unwrap();
        manager
            .start_if_ready(2, AbilityId::Berserk, long, now)
            .unwrap();

        manager.remove_expired(now + short);

        assert!(!manager.cooldowns.contains_key(&1));
        assert_eq!(
            manager
                .cooldowns
                .get(&2)
                .map(|slots| slots.iter().filter(|slot| slot.is_some()).count()),
            Some(1)
        );
        assert_eq!(manager.remaining(2, AbilityId::Berserk, now + short), short);
    }

    #[test]
    fn blocks_reactivation_until_expiry() {
        let mut manager = CooldownManager::default();
        let ability_id = AbilityId::SuperBreaker;
        let now = Instant::now();
        let duration = Duration::from_secs(30);
        assert_eq!(
            manager.start_if_ready(1, ability_id, duration, now),
            Ok(None)
        );

        let retry_time = now + Duration::from_secs(1);
        assert_eq!(
            manager.start_if_ready(1, ability_id, Duration::ZERO, retry_time),
            Ok(Some(Duration::from_secs(29)))
        );
        let expiry = now + duration;
        assert_eq!(
            manager.start_if_ready(1, ability_id, Duration::ZERO, expiry),
            Ok(None)
        );
        assert_eq!(manager.remaining(1, ability_id, expiry), Duration::ZERO);
    }

    #[test]
    #[ignore]
    #[allow(clippy::print_stdout)]
    fn bench_300ccu_cooldown_manager() {
        use std::hint::black_box;

        let mut manager = CooldownManager::default();
        let now = Instant::now();
        let abilities = AbilityId::ALL;
        for p in 1u128..=300 {
            for &ability in &abilities {
                let duration = Duration::from_secs(30 + (p as u64 % 60));
                let _ = manager.start_if_ready(p, ability, duration, now);
            }
        }

        let t_check = Instant::now();
        let mut active_cd = 0usize;
        for i in 0u128..100_000 {
            let p = (i % 350) + 1;
            let ability = abilities[(i as usize) % abilities.len()];
            if !manager.remaining(p, ability, now).is_zero() {
                active_cd += 1;
            }
        }
        black_box(active_cd);
        let check_elapsed = t_check.elapsed();

        let t_cleanup = Instant::now();
        manager.remove_expired(now + Duration::from_secs(120));
        black_box(manager.cooldowns.len());
        let cleanup_elapsed = t_cleanup.elapsed();

        println!(
            "[BENCH] cooldown_manager_300ccu_5abilities: 100k_remaining={:?}, cleanup_300x5={:?}",
            check_elapsed, cleanup_elapsed
        );
    }
}
