use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use pumpkin_plugin_api::scheduler::{cancel_task, schedule_delayed_task};
use pumpkin_plugin_api::{Context, Server};

use super::bossbar_manager::BossBarManager;
use super::bossbar_render;
use crate::settings::{SettingId, SettingsManager};
use crate::skills::skill_manager::player_uuid;

const TICK_DURATION: Duration = Duration::from_millis(50);

static SCHEDULER: Mutex<BossBarScheduler> = Mutex::new(BossBarScheduler {
    manager: None,
    generation: 0,
    wakeup: None,
    running: false,
});

struct BossBarScheduler {
    manager: Option<Weak<BossBarManager>>,
    generation: u64,
    wakeup: Option<Wakeup>,
    running: bool,
}

struct Wakeup {
    wake_at: Instant,
    task_id: Option<u32>,
}

#[derive(Debug, Eq, PartialEq)]
enum ScheduleAction {
    None,
    Cancel(u32),
    Schedule {
        generation: u64,
        wake_at: Instant,
        previous_task: Option<u32>,
    },
}

struct RunningGuard;

impl Drop for RunningGuard {
    fn drop(&mut self) {
        SCHEDULER.lock().expect("boss bar scheduler lock").running = false;
    }
}

impl BossBarScheduler {
    fn active_manager(&self) -> Option<Arc<BossBarManager>> {
        if self.running {
            return None;
        }
        self.manager.as_ref().and_then(Weak::upgrade)
    }

    fn plan(&mut self, next_wakeup: Option<Instant>) -> ScheduleAction {
        if self.running {
            return ScheduleAction::None;
        }
        let Some(wake_at) = next_wakeup else {
            let Some(previous) = self.wakeup.take() else {
                return ScheduleAction::None;
            };
            self.generation = self.generation.wrapping_add(1);
            return previous
                .task_id
                .map_or(ScheduleAction::None, ScheduleAction::Cancel);
        };
        if self
            .wakeup
            .as_ref()
            .is_some_and(|wake| wake.wake_at <= wake_at)
        {
            return ScheduleAction::None;
        }
        self.generation = self.generation.wrapping_add(1);
        let previous = self.wakeup.replace(Wakeup {
            wake_at,
            task_id: None,
        });
        ScheduleAction::Schedule {
            generation: self.generation,
            wake_at,
            previous_task: previous.and_then(|wake| wake.task_id),
        }
    }

    fn remember_task(&mut self, generation: u64, task_id: u32) -> bool {
        if self.generation == generation
            && let Some(wakeup) = &mut self.wakeup
        {
            wakeup.task_id = Some(task_id);
            return true;
        }
        false
    }

    fn claim(&mut self, generation: u64) -> Option<Arc<BossBarManager>> {
        if self.running || self.generation != generation || self.wakeup.take().is_none() {
            return None;
        }
        let manager = self.manager.as_ref().and_then(Weak::upgrade)?;
        self.running = true;
        Some(manager)
    }

    fn detach(&mut self) -> Option<u32> {
        self.manager = None;
        self.generation = self.generation.wrapping_add(1);
        self.wakeup.take().and_then(|wake| wake.task_id)
    }
}

pub(crate) fn register(context: &Context, manager: &Arc<BossBarManager>) {
    for player in context.get_server().get_all_players() {
        let uuid = player_uuid(&player);
        let enabled = SettingsManager::get_bool_for_uuid(uuid, SettingId::ShowBossBar);
        manager.add_player_uuid(uuid, enabled);
    }

    let previous_task = {
        let mut scheduler = SCHEDULER.lock().expect("boss bar scheduler lock");
        scheduler.manager = Some(Arc::downgrade(manager));
        scheduler.generation = scheduler.generation.wrapping_add(1);
        scheduler.wakeup.take().and_then(|wake| wake.task_id)
    };
    if let Some(task_id) = previous_task {
        cancel_task(task_id);
    }
    schedule_next();
}

pub(super) fn schedule_next() {
    let Some(manager) = SCHEDULER
        .lock()
        .expect("boss bar scheduler lock")
        .active_manager()
    else {
        return;
    };
    let next_wakeup = manager.next_wakeup();
    let action = SCHEDULER
        .lock()
        .expect("boss bar scheduler lock")
        .plan(next_wakeup);
    match action {
        ScheduleAction::None => {}
        ScheduleAction::Cancel(task_id) => cancel_task(task_id),
        ScheduleAction::Schedule {
            generation,
            wake_at,
            previous_task,
        } => {
            if let Some(task_id) = previous_task {
                cancel_task(task_id);
            }
            let delay = wake_at.saturating_duration_since(Instant::now());
            let task_id = schedule_delayed_task(delay_ticks(delay), move |server| async move {
                wake(&server, generation).await;
            });
            // Scheduling can yield to a callback that replaces or cancels this wakeup.
            let remembered = SCHEDULER
                .lock()
                .expect("boss bar scheduler lock")
                .remember_task(generation, task_id);
            if !remembered {
                cancel_task(task_id);
            }
        }
    }
}

pub(super) fn shutdown() {
    let previous_task = SCHEDULER.lock().expect("boss bar scheduler lock").detach();
    if let Some(task_id) = previous_task {
        cancel_task(task_id);
    }
}

async fn wake(server: &Server, generation: u64) {
    let Some(manager) = SCHEDULER
        .lock()
        .expect("boss bar scheduler lock")
        .claim(generation)
    else {
        return;
    };

    {
        let _running = RunningGuard;
        let now = Instant::now();
        manager.hide_expired(server, now).await;
        bossbar_render::render_dirty(&manager, server, Instant::now()).await;
    }

    schedule_next();
}

fn delay_ticks(delay: Duration) -> u64 {
    let ticks = delay.as_nanos().div_ceil(TICK_DURATION.as_nanos());
    u64::try_from(ticks).unwrap_or(u64::MAX).max(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn empty_scheduler() -> BossBarScheduler {
        BossBarScheduler {
            manager: None,
            generation: 0,
            wakeup: None,
            running: false,
        }
    }

    #[test]
    fn replaces_wakeup_only_for_earlier_deadline_and_cancels_when_idle() {
        let mut scheduler = empty_scheduler();
        let earlier = Instant::now();
        let later = earlier + TICK_DURATION;

        assert_eq!(scheduler.plan(None), ScheduleAction::None);

        let ScheduleAction::Schedule {
            generation: first,
            previous_task,
            ..
        } = scheduler.plan(Some(later))
        else {
            panic!("expected initial schedule");
        };
        assert_eq!(previous_task, None);
        assert!(scheduler.remember_task(first, 10));
        assert_eq!(scheduler.plan(Some(later)), ScheduleAction::None);

        let ScheduleAction::Schedule {
            generation: second,
            previous_task,
            ..
        } = scheduler.plan(Some(earlier))
        else {
            panic!("expected earlier schedule to replace later one");
        };
        assert_eq!(previous_task, Some(10));
        assert!(!scheduler.remember_task(first, 11));
        assert!(scheduler.remember_task(second, 12));

        assert_eq!(scheduler.plan(None), ScheduleAction::Cancel(12));
        assert!(!scheduler.remember_task(second, 13));
        assert_eq!(scheduler.plan(None), ScheduleAction::None);
    }

    #[test]
    fn defers_planning_while_a_wake_pass_is_running() {
        let mut scheduler = empty_scheduler();
        scheduler.running = true;

        assert_eq!(
            scheduler.plan(Some(Instant::now() + TICK_DURATION)),
            ScheduleAction::None
        );
        assert_eq!(scheduler.plan(None), ScheduleAction::None);
    }

    #[test]
    fn rounds_delay_up_to_the_next_tick() {
        assert_eq!(delay_ticks(Duration::ZERO), 1);
        assert_eq!(delay_ticks(TICK_DURATION), 1);
        assert_eq!(delay_ticks(TICK_DURATION + Duration::from_nanos(1)), 2);
        assert_eq!(delay_ticks(Duration::from_millis(200)), 4);
    }
}
