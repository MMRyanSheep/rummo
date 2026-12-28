use std::cmp::{Ordering, Reverse};
use std::collections::BinaryHeap;
use std::future::{Future, poll_fn};
use std::mem;
use std::path::Path;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::Poll;
use std::time::{Duration, Instant};

use pumpkin_plugin_api::boss_bar::{BossBar, BossBarColor, BossBarDivision};
use pumpkin_plugin_api::text::TextComponent;
use pumpkin_plugin_api::{Player, Result, Server};
use serde::Deserialize;

use super::bossbar_scheduler;
use crate::config;
use crate::fast_hash::{FxHashMap, FxHashSet};
use crate::skills::skill_manager::{SkillInfo, SkillType, to_pumpkin_uuid};

const DEFAULT_CONFIG: &str = include_str!("../../config/bossbar.toml");
const RENDER_DELAY_TICKS: u64 = 4;
const RENDER_DELAY: Duration = Duration::from_millis(50 * RENDER_DELAY_TICKS);
const HIDE_AFTER: Duration = Duration::from_secs(5);
const CONCURRENT_BAR_OPS: usize = 32;
// Vanilla boss bar is 182px wide; changes smaller than ~0.5px are invisible.
const HEALTH_EPSILON: f32 = 1.0 / 364.0;

#[derive(Deserialize)]
struct BossBarConfig {
    color: Option<String>,
}

struct ExpirationRecord {
    expires_at: Instant,
    generation: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct ExpirationEntry {
    expires_at: Instant,
    generation: u64,
    uuid: u128,
}

impl Ord for ExpirationEntry {
    fn cmp(&self, other: &Self) -> Ordering {
        self.expires_at
            .cmp(&other.expires_at)
            .then_with(|| self.generation.cmp(&other.generation))
            .then_with(|| self.uuid.cmp(&other.uuid))
    }
}

impl PartialOrd for ExpirationEntry {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[derive(Default)]
struct BossBarState {
    online_players: FxHashSet<u128>,
    disabled_players: FxHashSet<u128>,
    bars: FxHashMap<u128, Arc<PlayerBossBar>>,
    dirty: FxHashMap<u128, (SkillType, SkillInfo)>,
    render_at: Option<Instant>,
    expires_at: FxHashMap<u128, ExpirationRecord>,
    expiration_queue: BinaryHeap<Reverse<ExpirationEntry>>,
    next_generation: u64,
}

impl BossBarState {
    fn mark_online(&mut self, uuid: u128, enabled: bool) {
        self.online_players.insert(uuid);
        if enabled {
            self.disabled_players.remove(&uuid);
        } else {
            self.disabled_players.insert(uuid);
        }
    }

    fn set_enabled(&mut self, uuid: u128, enabled: bool) -> Option<Arc<PlayerBossBar>> {
        if enabled {
            self.disabled_players.remove(&uuid);
            return None;
        }
        if self.online_players.contains(&uuid) {
            self.disabled_players.insert(uuid);
        }
        self.dirty.remove(&uuid);
        if self.dirty.is_empty() {
            self.render_at = None;
        }
        self.expires_at.remove(&uuid);
        self.bars.remove(&uuid)
    }

    fn mark_offline(&mut self, uuid: u128) -> Option<Arc<PlayerBossBar>> {
        self.online_players.remove(&uuid);
        self.disabled_players.remove(&uuid);
        self.dirty.remove(&uuid);
        if self.dirty.is_empty() {
            self.render_at = None;
        }
        self.expires_at.remove(&uuid);
        self.bars.remove(&uuid)
    }

    fn record_experience_update(
        &mut self,
        skill: SkillType,
        info: SkillInfo,
        now: Instant,
    ) -> bool {
        let uuid = info.player_uuid;
        if !self.online_players.contains(&uuid) || self.disabled_players.contains(&uuid) {
            return false;
        }
        self.dirty.insert(uuid, (skill, info));
        if self.render_at.is_none() {
            self.render_at = Some(now + RENDER_DELAY);
        }
        let deadline = now + HIDE_AFTER;
        if let Some(record) = self.expires_at.get_mut(&uuid) {
            record.expires_at = deadline;
        } else {
            self.next_generation = self.next_generation.wrapping_add(1);
            let generation = self.next_generation;
            self.expires_at.insert(
                uuid,
                ExpirationRecord {
                    expires_at: deadline,
                    generation,
                },
            );
            self.expiration_queue.push(Reverse(ExpirationEntry {
                expires_at: deadline,
                generation,
                uuid,
            }));
        }
        true
    }

    fn prune_stale_expirations_before(&mut self, limit: Option<Instant>) {
        while let Some(entry) = self.expiration_queue.peek() {
            if limit.is_some_and(|bound| entry.0.expires_at >= bound) {
                break;
            }
            let Some(record) = self.expires_at.get(&entry.0.uuid) else {
                self.expiration_queue.pop();
                continue;
            };
            if record.generation != entry.0.generation {
                self.expiration_queue.pop();
                continue;
            }
            // Re-queue extended entries immediately so stale deadlines never cause 1-tick wake storms.
            if record.expires_at > entry.0.expires_at {
                let updated_expires_at = record.expires_at;
                if let Some(Reverse(mut popped)) = self.expiration_queue.pop() {
                    popped.expires_at = updated_expires_at;
                    self.expiration_queue.push(Reverse(popped));
                }
                continue;
            }
            break;
        }
    }

    fn next_wakeup(&mut self) -> Option<Instant> {
        self.prune_stale_expirations_before(self.render_at);
        let next_hide = self.expiration_queue.peek().map(|entry| entry.0.expires_at);
        match (self.render_at, next_hide) {
            (Some(render), Some(hide)) => Some(render.min(hide)),
            (Some(render), None) => Some(render),
            (None, Some(hide)) => Some(hide),
            (None, None) => None,
        }
    }

    fn take_due_dirty(&mut self, now: Instant) -> Vec<(SkillType, SkillInfo)> {
        if !self.render_at.is_some_and(|render_at| render_at <= now) {
            return Vec::new();
        }
        self.render_at = None;
        self.dirty.values().copied().collect()
    }

    fn take_expired_uuids(&mut self, now: Instant) -> Vec<u128> {
        let mut expired = Vec::new();
        while self
            .expiration_queue
            .peek()
            .is_some_and(|entry| entry.0.expires_at <= now)
        {
            let Some(Reverse(entry)) = self.expiration_queue.pop() else {
                break;
            };
            let Some(record) = self.expires_at.get(&entry.uuid) else {
                continue;
            };
            if record.generation != entry.generation {
                continue;
            }
            if record.expires_at > now {
                self.expiration_queue.push(Reverse(ExpirationEntry {
                    expires_at: record.expires_at,
                    generation: entry.generation,
                    uuid: entry.uuid,
                }));
                continue;
            }
            self.expires_at.remove(&entry.uuid);
            self.dirty.remove(&entry.uuid);
            expired.push(entry.uuid);
        }
        if self.dirty.is_empty() {
            self.render_at = None;
        }
        expired
    }
}

pub(crate) struct BossBarManager {
    color: BossBarColor,
    state: Mutex<BossBarState>,
}

impl BossBarManager {
    pub(crate) fn load(path: &Path) -> Result<Self> {
        let color = config::load(path, DEFAULT_CONFIG, |config: BossBarConfig| {
            match config.color.as_deref().unwrap_or("green") {
                "pink" => Ok(BossBarColor::Pink),
                "blue" => Ok(BossBarColor::Blue),
                "red" => Ok(BossBarColor::Red),
                "green" => Ok(BossBarColor::Green),
                "yellow" => Ok(BossBarColor::Yellow),
                "purple" => Ok(BossBarColor::Purple),
                "white" => Ok(BossBarColor::White),
                color => Err(format!("Invalid boss bar color {color:?}")),
            }
        })?;
        Ok(Self {
            color,
            state: Mutex::default(),
        })
    }

    pub(crate) fn add_player_uuid(&self, uuid: u128, enabled: bool) {
        self.state
            .lock()
            .expect("boss bar state lock")
            .mark_online(uuid, enabled);
    }

    pub(crate) async fn set_player_enabled_uuid(&self, uuid: u128, enabled: bool) {
        let removed = self
            .state
            .lock()
            .expect("boss bar state lock")
            .set_enabled(uuid, enabled);
        if !enabled {
            bossbar_scheduler::schedule_next();
        }
        if let Some(bar) = removed {
            bar.remove_all().await;
        }
    }

    pub(crate) async fn remove_player_uuid(&self, uuid: u128) {
        let removed = self
            .state
            .lock()
            .expect("boss bar state lock")
            .mark_offline(uuid);
        bossbar_scheduler::schedule_next();
        if let Some(bar) = removed {
            bar.remove_all().await;
        }
    }

    pub(crate) fn experience_updated(&self, skill: SkillType, info: SkillInfo) {
        let now = Instant::now();
        let needs_schedule = {
            let mut state = self.state.lock().expect("boss bar state lock");
            let had_render = state.render_at.is_some();
            let updated = state.record_experience_update(skill, info, now);
            // RENDER_DELAY < HIDE_AFTER, so when a render wakeup is already scheduled,
            // extending or adding a 5s expiration can never move the next wakeup earlier.
            updated && !had_render
        };
        if needs_schedule {
            bossbar_scheduler::schedule_next();
        }
    }

    pub(super) fn next_wakeup(&self) -> Option<Instant> {
        self.state
            .lock()
            .expect("boss bar state lock")
            .next_wakeup()
    }

    pub(super) fn take_due_dirty(&self, now: Instant) -> Vec<(SkillType, SkillInfo)> {
        self.state
            .lock()
            .expect("boss bar state lock")
            .take_due_dirty(now)
    }

    pub(super) fn get_or_create_bar(
        &self,
        uuid: u128,
        initial_title: &str,
    ) -> Option<Arc<PlayerBossBar>> {
        {
            let state = self.state.lock().expect("boss bar state lock");
            if !state.online_players.contains(&uuid) || state.disabled_players.contains(&uuid) {
                return None;
            }
            if let Some(bar) = state.bars.get(&uuid) {
                return Some(Arc::clone(bar));
            }
        }

        let created = Arc::new(PlayerBossBar::new(initial_title, self.color));

        let mut state = self.state.lock().expect("boss bar state lock");
        if !state.online_players.contains(&uuid) || state.disabled_players.contains(&uuid) {
            return None;
        }
        Some(Arc::clone(
            state
                .bars
                .entry(uuid)
                .or_insert_with(|| Arc::clone(&created)),
        ))
    }

    pub(super) fn is_current_bar(&self, uuid: u128, bar: &Arc<PlayerBossBar>) -> bool {
        self.state
            .lock()
            .expect("boss bar state lock")
            .bars
            .get(&uuid)
            .is_some_and(|current| Arc::ptr_eq(current, bar))
    }

    pub(super) fn clear_rendered(
        &self,
        bar: &Arc<PlayerBossBar>,
        skill: SkillType,
        info: SkillInfo,
    ) {
        let mut state = self.state.lock().expect("boss bar state lock");
        let uuid = info.player_uuid;
        // Rendering can yield to an experience update or a player reconnect.
        if state.dirty.get(&uuid) == Some(&(skill, info))
            && state
                .bars
                .get(&uuid)
                .is_some_and(|current| Arc::ptr_eq(current, bar))
        {
            state.dirty.remove(&uuid);
        }
    }

    pub(super) fn clear_dirty_if_unchanged(&self, skill: SkillType, info: SkillInfo) {
        let mut state = self.state.lock().expect("boss bar state lock");
        if state.dirty.get(&info.player_uuid) == Some(&(skill, info)) {
            state.dirty.remove(&info.player_uuid);
        }
    }

    pub(super) async fn hide_expired(&self, server: &Server, now: Instant) {
        let expired = {
            let mut state = self.state.lock().expect("boss bar state lock");
            let uuids = state.take_expired_uuids(now);
            uuids
                .into_iter()
                .filter_map(|uuid| state.bars.get(&uuid).map(|bar| (uuid, Arc::clone(bar))))
                .collect::<Vec<_>>()
        };
        for chunk in expired.chunks(CONCURRENT_BAR_OPS) {
            let mut futures: Vec<Pin<Box<dyn Future<Output = ()> + '_>>> =
                Vec::with_capacity(chunk.len());
            for (uuid, bar) in chunk {
                let uuid = *uuid;
                let bar = Arc::clone(bar);
                futures.push(Box::pin(async move {
                    if let Some(player) = server.get_player_by_uuid(to_pumpkin_uuid(uuid)) {
                        bar.hide(player).await;
                    } else {
                        // `remove_all` cleans up the host bar, so drop it instead of reusing it.
                        self.forget_bar(uuid, &bar);
                        bar.remove_all().await;
                    }
                }));
            }
            run_concurrent_unit_batch(futures).await;
        }
    }

    fn forget_bar(&self, uuid: u128, bar: &Arc<PlayerBossBar>) {
        let mut state = self.state.lock().expect("boss bar state lock");
        if state
            .bars
            .get(&uuid)
            .is_some_and(|current| Arc::ptr_eq(current, bar))
        {
            state.bars.remove(&uuid);
        }
    }

    pub(crate) async fn shutdown(&self) {
        bossbar_scheduler::shutdown();
        let state = mem::take(&mut *self.state.lock().expect("boss bar state lock"));
        let bars: Vec<Arc<PlayerBossBar>> = state.bars.into_values().collect();
        for chunk in bars.chunks(CONCURRENT_BAR_OPS) {
            let mut futures: Vec<Pin<Box<dyn Future<Output = ()> + '_>>> =
                Vec::with_capacity(chunk.len());
            for bar in chunk {
                let bar = Arc::clone(bar);
                futures.push(Box::pin(async move {
                    bar.remove_all().await;
                }));
            }
            run_concurrent_unit_batch(futures).await;
        }
    }
}

pub(super) async fn run_concurrent_unit_batch(
    mut futures: Vec<Pin<Box<dyn Future<Output = ()> + '_>>>,
) {
    if futures.is_empty() {
        return;
    }
    poll_fn(|cx| {
        let mut index = 0;
        while index < futures.len() {
            if futures[index].as_mut().poll(cx).is_ready() {
                drop(futures.swap_remove(index));
            } else {
                index += 1;
            }
        }
        if futures.is_empty() {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    })
    .await;
}

struct RenderedState {
    visible: bool,
    last_title: Option<String>,
    last_health: Option<f32>,
}

impl RenderedState {
    fn diff(&self, title: &str, health: f32) -> (bool, bool) {
        (
            self.last_title.as_deref() != Some(title),
            health_changed(self.last_health, health),
        )
    }
}

fn health_changed(previous: Option<f32>, current: f32) -> bool {
    match previous {
        None => true,
        Some(prev) if current == 0.0 || current == 1.0 => prev != current,
        Some(prev) => (prev - current).abs() >= HEALTH_EPSILON,
    }
}

pub(super) struct PlayerBossBar {
    bar: BossBar,
    rendered: Mutex<RenderedState>,
}

impl PlayerBossBar {
    fn new(initial_title: &str, color: BossBarColor) -> Self {
        Self {
            bar: BossBar::new(
                TextComponent::text(initial_title),
                color,
                BossBarDivision::NoDivision,
            ),
            rendered: Mutex::new(RenderedState {
                visible: false,
                last_title: Some(initial_title.to_owned()),
                last_health: None,
            }),
        }
    }

    pub(super) async fn sync_presentation(&self, title: &str, health: f32) {
        let (need_title, need_health) = self
            .rendered
            .lock()
            .expect("boss bar rendered lock")
            .diff(title, health);
        if need_title {
            self.bar.set_title(TextComponent::text(title)).await;
            self.rendered
                .lock()
                .expect("boss bar rendered lock")
                .last_title = Some(title.to_owned());
        }
        if need_health {
            self.bar.set_health(health).await;
            self.rendered
                .lock()
                .expect("boss bar rendered lock")
                .last_health = Some(health);
        }
    }

    pub(super) fn is_visible(&self) -> bool {
        self.rendered
            .lock()
            .expect("boss bar rendered lock")
            .visible
    }

    pub(super) async fn show(&self, player: Player) {
        self.bar.add_player(player).await;
        self.rendered
            .lock()
            .expect("boss bar rendered lock")
            .visible = true;
    }

    async fn hide(&self, player: Player) {
        let was_visible = {
            let mut rendered = self.rendered.lock().expect("boss bar rendered lock");
            mem::replace(&mut rendered.visible, false)
        };
        if was_visible {
            self.bar.remove_player(player).await;
        }
    }

    pub(super) async fn remove_all(&self) {
        let was_visible = {
            let mut rendered = self.rendered.lock().expect("boss bar rendered lock");
            mem::replace(&mut rendered.visible, false)
        };
        if was_visible {
            self.bar.remove_all().await;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;

    fn skill_info(player_uuid: u128, experience: u32) -> SkillInfo {
        SkillInfo {
            player_uuid,
            skill_id: SkillType::Mining.id(),
            level: 1,
            experience,
            required_experience: Some(100),
        }
    }

    #[test]
    fn overwrites_invalid_bossbar_config_file_with_defaults() {
        let timestamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
        let path = std::env::temp_dir().join(format!(
            "rummo-bossbar-{}-{}.toml",
            std::process::id(),
            timestamp.as_nanos()
        ));

        fs::write(&path, "color = \"cyan\"\n").unwrap();
        let manager = BossBarManager::load(&path).unwrap();
        assert!(matches!(manager.color, BossBarColor::Green));
        assert_eq!(fs::read_to_string(&path).unwrap(), DEFAULT_CONFIG);

        fs::remove_file(path.with_added_extension("bak")).unwrap();
        fs::remove_file(&path).unwrap();
    }

    #[test]
    fn tracks_online_players_and_batches_render_delay() {
        let mut state = BossBarState::default();
        let t0 = Instant::now();

        assert!(!state.record_experience_update(SkillType::Mining, skill_info(1, 10), t0));
        assert_eq!(state.next_wakeup(), None);

        state.mark_online(1, true);
        assert!(state.record_experience_update(SkillType::Mining, skill_info(1, 10), t0));
        assert_eq!(state.next_wakeup(), Some(t0 + RENDER_DELAY));

        // Subsequent updates within the batch window keep the original render deadline and heap size.
        let t1 = t0 + Duration::from_millis(50);
        assert!(state.record_experience_update(SkillType::Mining, skill_info(1, 20), t1));
        assert_eq!(state.next_wakeup(), Some(t0 + RENDER_DELAY));
        assert_eq!(state.expiration_queue.len(), 1);

        assert!(state.take_due_dirty(t1).is_empty());
        let due = state.take_due_dirty(t0 + RENDER_DELAY);
        assert_eq!(due, vec![(SkillType::Mining, skill_info(1, 20))]);
        assert_eq!(state.render_at, None);
        // Extended expiration is promoted eagerly so no stale wakeup fires at `t0 + HIDE_AFTER`.
        assert_eq!(state.next_wakeup(), Some(t1 + HIDE_AFTER));
    }

    #[test]
    fn re_queues_extended_expiration_and_prunes_offline_players() {
        let mut state = BossBarState::default();
        let t0 = Instant::now();
        state.mark_online(1, true);
        state.mark_online(2, true);

        state.record_experience_update(SkillType::Mining, skill_info(1, 10), t0);
        state.record_experience_update(
            SkillType::Mining,
            skill_info(2, 10),
            t0 + Duration::from_secs(1),
        );

        // Extend player 1's deadline by 2 seconds; the heap still holds one entry per player.
        let t2 = t0 + Duration::from_secs(2);
        state.record_experience_update(SkillType::Mining, skill_info(1, 20), t2);
        assert_eq!(state.expiration_queue.len(), 2);

        // At t0 + 5s, player 1's original heap entry pops and re-queues for t2 + 5s.
        assert!(state.take_expired_uuids(t0 + HIDE_AFTER).is_empty());
        assert_eq!(state.expiration_queue.len(), 2);
        assert_eq!(state.expires_at.len(), 2);

        // Player 2 disconnects before expiring; stale entry is pruned and does not expire.
        state.mark_offline(2);
        assert!(
            state
                .take_expired_uuids(t0 + Duration::from_secs(6))
                .is_empty()
        );
        assert_eq!(state.next_wakeup(), Some(t0 + RENDER_DELAY));
        state.take_due_dirty(t0 + RENDER_DELAY);
        assert_eq!(state.next_wakeup(), Some(t2 + HIDE_AFTER));

        // Player 1 expires at t2 + 5s, leaving the scheduler completely idle.
        assert_eq!(state.take_expired_uuids(t2 + HIDE_AFTER), vec![1]);
        assert_eq!(state.next_wakeup(), None);
    }

    #[test]
    fn ignores_stale_generation_after_reconnect() {
        let mut state = BossBarState::default();
        let t0 = Instant::now();
        state.mark_online(1, true);
        state.record_experience_update(SkillType::Mining, skill_info(1, 10), t0);
        state.mark_offline(1);

        let t3 = t0 + Duration::from_secs(3);
        state.mark_online(1, true);
        state.record_experience_update(SkillType::Mining, skill_info(1, 20), t3);

        // Old session's entry at t0 + 5s is discarded without affecting the reconnected session.
        assert!(state.take_expired_uuids(t0 + HIDE_AFTER).is_empty());
        assert_eq!(state.expires_at.len(), 1);
        assert_eq!(state.take_expired_uuids(t3 + HIDE_AFTER), vec![1]);
        assert_eq!(state.next_wakeup(), None);
    }

    #[test]
    fn suppresses_updates_and_clears_pending_state_when_player_disables_boss_bar() {
        let mut state = BossBarState::default();
        let t0 = Instant::now();

        state.mark_online(1, false);
        assert!(!state.record_experience_update(SkillType::Mining, skill_info(1, 10), t0));
        assert_eq!(state.next_wakeup(), None);

        state.set_enabled(1, true);
        assert!(state.record_experience_update(SkillType::Mining, skill_info(1, 20), t0));
        assert_eq!(state.next_wakeup(), Some(t0 + RENDER_DELAY));

        state.set_enabled(1, false);
        assert!(state.dirty.is_empty());
        assert!(state.expires_at.is_empty());
        assert_eq!(state.render_at, None);
        assert_eq!(state.next_wakeup(), None);
        assert!(!state.record_experience_update(SkillType::Mining, skill_info(1, 30), t0));

        state.mark_offline(1);
        assert!(!state.disabled_players.contains(&1));
    }

    #[test]
    fn diffs_title_and_health_with_half_pixel_threshold() {
        let state = RenderedState {
            visible: true,
            last_title: Some("Mining Lv.1 — 10 / 100 XP".into()),
            last_health: Some(0.5),
        };

        assert_eq!(state.diff("Mining Lv.1 — 10 / 100 XP", 0.5), (false, false));
        assert_eq!(
            state.diff("Mining Lv.1 — 11 / 100 XP", 0.5 + HEALTH_EPSILON * 0.5),
            (true, false)
        );
        assert_eq!(
            state.diff("Mining Lv.1 — 10 / 100 XP", 0.5 + HEALTH_EPSILON * 1.1),
            (false, true)
        );
        assert!(health_changed(None, 0.0));
        assert!(health_changed(Some(0.001), 0.0));
        assert!(!health_changed(Some(0.0), 0.0));
        assert!(health_changed(Some(0.999), 1.0));
        assert!(!health_changed(Some(1.0), 1.0));
    }

    #[test]
    #[ignore]
    #[allow(clippy::print_stdout)]
    fn bench_300ccu_bossbar_scheduler_state() {
        use std::hint::black_box;

        let mut state = BossBarState::default();
        let t0 = Instant::now();
        for p in 1u128..=300 {
            state.mark_online(p, true);
        }

        // Warm up 300 staggered players across 5 seconds (100 ticks).
        for tick in 0u64..100 {
            let now = t0 + Duration::from_millis(tick * 50);
            for offset in 0..3u128 {
                let p = (tick as u128 * 3 + offset) + 1;
                state.record_experience_update(SkillType::Mining, skill_info(p, 10), now);
            }
        }
        // Now simulate 100 more ticks (5s..10s) of continuous 300-CCU activity (150 XP updates/tick = 15,000 updates).
        let start = Instant::now();
        let mut wakeups = 0usize;
        let mut total_dirty = 0usize;
        let mut next_wake = state.next_wakeup();
        for tick in 100u64..200 {
            let now = t0 + Duration::from_millis(tick * 50);
            for i in 0u128..150 {
                let p = ((tick as u128 * 150 + i) % 300) + 1;
                state.record_experience_update(
                    SkillType::Mining,
                    skill_info(p, (tick as u32) * 10 + i as u32),
                    now,
                );
            }
            if next_wake.is_some_and(|w| w <= now) {
                wakeups += 1;
                let _ = black_box(state.take_expired_uuids(now));
                let due = state.take_due_dirty(now);
                total_dirty += due.len();
                for (_, info) in due {
                    state.dirty.remove(&info.player_uuid);
                }
                next_wake = state.next_wakeup();
            } else {
                let candidate = state.next_wakeup();
                if let (Some(cur), Some(cand)) = (next_wake, candidate) {
                    if cand < cur {
                        next_wake = Some(cand);
                    }
                } else if next_wake.is_none() {
                    next_wake = candidate;
                }
            }
        }
        let elapsed = start.elapsed();
        println!(
            "[BENCH] bossbar_state_300ccu_100ticks: {:?} (wakeups={}, total_dirty={})",
            elapsed, wakeups, total_dirty
        );
    }
}
