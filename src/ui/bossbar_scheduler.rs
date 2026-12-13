use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use pumpkin_plugin_api::Context;
use pumpkin_plugin_api::scheduler::schedule_repeating_task;

use super::bossbar_manager::BossBarManager;
use super::bossbar_render;

const UPDATE_INTERVAL_TICKS: u64 = 4;
const HIDE_AFTER: Duration = Duration::from_secs(5);

struct UpdateGuard(Arc<AtomicBool>);

impl Drop for UpdateGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

pub(crate) fn register(context: &Context, manager: &Arc<BossBarManager>) {
    for player in context.get_server().get_all_players() {
        manager.add_player(&player);
    }

    let manager = Arc::downgrade(manager);
    let updating = Arc::new(AtomicBool::new(false));
    schedule_repeating_task(
        UPDATE_INTERVAL_TICKS,
        UPDATE_INTERVAL_TICKS,
        move |server| {
            let manager = manager.clone();
            let updating = Arc::clone(&updating);
            async move {
                // Async host calls can yield, so avoid overlapping passes over the same bars.
                if updating
                    .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
                    .is_err()
                {
                    return;
                }
                let _update = UpdateGuard(updating);
                if let Some(manager) = manager.upgrade() {
                    manager.hide_expired(HIDE_AFTER).await;
                    bossbar_render::render_dirty(&manager, &server).await;
                }
            }
        },
    );
}
