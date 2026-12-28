//! Rupture: sword hits can make a player bleed, losing health every tick for a short while.

use std::sync::{LazyLock, Mutex};

use pumpkin_plugin_api::common::GameMode;
use pumpkin_plugin_api::scheduler::{cancel_task, schedule_repeating_task};
use pumpkin_plugin_api::{Player, Server};

use super::config::RuptureConfig;
use crate::fast_hash::FxHashMap;
use crate::skills::skill_manager::{player_uuid, to_pumpkin_uuid};

/// Chance and damage at level 1.
pub(super) const MIN_CHANCE: f64 = 0.15;
pub(super) const MIN_DAMAGE_PER_TICK: f32 = 0.1;
/// Bleeding never takes a player below this.
const MIN_HEALTH: f32 = 1.0;

#[derive(Default)]
struct RuptureState {
    bleeding: FxHashMap<u128, Bleed>,
    task_id: Option<u32>,
    generation: u64,
    armed: bool,
}

static STATE: LazyLock<Mutex<RuptureState>> = LazyLock::new(|| Mutex::new(RuptureState::default()));

#[derive(Clone, Copy, Debug, PartialEq)]
struct Bleed {
    damage_per_tick: f32,
    remaining_ticks: u32,
}

/// Rupture schedules its 1-tick task on demand when bleeding begins, so idle servers pay zero tick cost.
pub(crate) fn register() {}

pub(crate) fn clear() {
    let task_id = {
        let mut state = STATE.lock().expect("bleeding lock");
        state.bleeding.clear();
        state.armed = false;
        state.generation = state.generation.wrapping_add(1);
        state.task_id.take()
    };
    if let Some(task_id) = task_id {
        cancel_task(task_id);
    }
}

/// Rolls the rupture chance and starts or refreshes the target's bleeding.
pub(crate) fn try_rupture(config: &RuptureConfig, target: &Player, level: u32) {
    if fastrand::f64() >= chance(config, level) {
        return;
    }
    let target_id = player_uuid(target);
    let schedule_generation = {
        let mut state = STATE.lock().expect("bleeding lock");
        start(
            &mut state.bleeding,
            target_id,
            damage_per_tick(config, level),
            config.duration_ticks,
        );
        if state.armed {
            None
        } else {
            state.armed = true;
            state.generation = state.generation.wrapping_add(1);
            Some(state.generation)
        }
    };
    if let Some(generation) = schedule_generation {
        let task_id = schedule_repeating_task(1, 1, move |server| async move {
            tick(&server, generation);
        });
        let remembered = {
            let mut state = STATE.lock().expect("bleeding lock");
            if state.armed && state.generation == generation {
                state.task_id = Some(task_id);
                true
            } else {
                false
            }
        };
        if !remembered {
            cancel_task(task_id);
        }
    }
}

fn tick(server: &Server, generation: u64) {
    // Take this tick's damage first so that the lock is not held across host calls.
    let (due, cancel_id) = {
        let mut state = STATE.lock().expect("bleeding lock");
        if state.generation != generation {
            return;
        }
        if state.bleeding.is_empty() {
            state.armed = false;
            state.generation = state.generation.wrapping_add(1);
            (Vec::new(), state.task_id.take())
        } else {
            let due = advance(&mut state.bleeding);
            let cancel_id = if state.bleeding.is_empty() {
                state.armed = false;
                state.generation = state.generation.wrapping_add(1);
                state.task_id.take()
            } else {
                None
            };
            (due, cancel_id)
        }
    };
    if let Some(task_id) = cancel_id {
        cancel_task(task_id);
    }
    if due.is_empty() {
        return;
    }

    let mut dead_ids = Vec::new();
    for (id, damage) in due {
        // Offline players are skipped; their bleeding still runs out.
        let Some(player) = server.get_player_by_uuid(to_pumpkin_uuid(id)) else {
            continue;
        };
        let health = player.get_health();
        if health <= 0.0 {
            // Died from something else; do not carry the bleeding over to the respawn.
            dead_ids.push(id);
        } else if health > MIN_HEALTH
            && matches!(
                player.get_gamemode(),
                GameMode::Survival | GameMode::Adventure
            )
        {
            let remaining = bleed_health(health, damage);
            if remaining < health {
                player.set_health(remaining);
            }
        }
    }

    if !dead_ids.is_empty() {
        let cancel_after_death = {
            let mut state = STATE.lock().expect("bleeding lock");
            for id in dead_ids {
                state.bleeding.remove(&id);
            }
            if state.armed && state.bleeding.is_empty() {
                state.armed = false;
                state.generation = state.generation.wrapping_add(1);
                state.task_id.take()
            } else {
                None
            }
        };
        if let Some(task_id) = cancel_after_death {
            cancel_task(task_id);
        }
    }
}

/// Refreshes the duration without stacking, keeping the stronger damage.
fn start(
    bleeding: &mut FxHashMap<u128, Bleed>,
    target_id: u128,
    damage_per_tick: f32,
    duration_ticks: u32,
) {
    let bleed = bleeding.entry(target_id).or_insert(Bleed {
        damage_per_tick,
        remaining_ticks: duration_ticks,
    });
    bleed.damage_per_tick = bleed.damage_per_tick.max(damage_per_tick);
    bleed.remaining_ticks = duration_ticks;
}

/// Spends one tick of every bleed, returning the damage due and dropping finished ones.
fn advance(bleeding: &mut FxHashMap<u128, Bleed>) -> Vec<(u128, f32)> {
    let mut due = Vec::with_capacity(bleeding.len());
    bleeding.retain(|&id, bleed| {
        due.push((id, bleed.damage_per_tick));
        bleed.remaining_ticks -= 1;
        bleed.remaining_ticks > 0
    });
    due
}

fn bleed_health(health: f32, damage: f32) -> f32 {
    (health - damage).max(MIN_HEALTH).min(health)
}

/// How far `level` is from level 1 to the level where rupture stops growing, from 0 to 1.
fn growth(config: &RuptureConfig, level: u32) -> f64 {
    f64::from(level.clamp(1, config.max_level) - 1) / f64::from(config.max_level - 1)
}

pub(crate) fn chance(config: &RuptureConfig, level: u32) -> f64 {
    MIN_CHANCE + (config.max_chance - MIN_CHANCE) * growth(config, level)
}

pub(crate) fn damage_per_tick(config: &RuptureConfig, level: u32) -> f32 {
    MIN_DAMAGE_PER_TICK
        + (config.max_damage_per_tick - MIN_DAMAGE_PER_TICK) * growth(config, level) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grows_linearly_until_level_90() {
        let config = RuptureConfig::default();
        for (level, expected_chance, expected_damage) in
            [(1, 0.15, 0.1), (90, 0.66, 0.3), (u32::MAX, 0.66, 0.3)]
        {
            assert!((chance(&config, level) - expected_chance).abs() < 1e-9);
            assert!((damage_per_tick(&config, level) - expected_damage).abs() < 1e-6);
        }
        let step = chance(&config, 2) - chance(&config, 1);
        assert!((chance(&config, 46) - chance(&config, 45) - step).abs() < 1e-9);
    }

    #[test]
    fn refreshes_without_stacking_and_expires() {
        let mut bleeding = FxHashMap::default();
        start(&mut bleeding, 1, 0.3, 3);
        assert_eq!(advance(&mut bleeding), [(1, 0.3)]);
        start(&mut bleeding, 1, 0.1, 3);
        for _ in 0..3 {
            assert_eq!(advance(&mut bleeding), [(1, 0.3)]);
        }
        assert!(bleeding.is_empty());
    }

    #[test]
    fn never_bleeds_below_one_health() {
        assert_eq!(bleed_health(20.0, 0.5), 19.5);
        assert_eq!(bleed_health(1.2, 0.5), 1.0);
        assert_eq!(bleed_health(0.5, 0.5), 0.5);
    }

    #[test]
    #[ignore]
    #[allow(clippy::print_stdout)]
    fn bench_300ccu_rupture_bleed_tick() {
        use std::hint::black_box;
        use std::time::Instant;

        let config = RuptureConfig::default();
        let mut bleeding = FxHashMap::default();
        for p in 1u128..=300 {
            let lv = (p as u32 % 100) + 1;
            start(&mut bleeding, p, damage_per_tick(&config, lv), 120);
        }

        let start_time = Instant::now();
        let mut total_due = 0usize;
        for tick in 0u32..100 {
            // 30 sword hits per tick refreshing/applying bleed across 300 CCU.
            for j in 0u32..30 {
                let p = u128::from(((tick * 30 + j) % 300) + 1);
                let lv = ((tick + j) % 100) + 1;
                start(&mut bleeding, p, damage_per_tick(&config, lv), 120);
            }
            let due = advance(&mut bleeding);
            total_due += due.len();
            let mut hp_acc = 0.0f32;
            for (_, dmg) in due {
                hp_acc += bleed_health(20.0, dmg);
            }
            black_box(hp_acc);
        }
        black_box(total_due);
        println!(
            "[BENCH] rupture_bleed_300ccu_100ticks: {:?} (total_due={})",
            start_time.elapsed(),
            total_due
        );
    }
}
