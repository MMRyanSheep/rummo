mod cache;
mod sqlite;

use std::mem;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};

use pumpkin_plugin_api::Result;
use pumpkin_plugin_api::scheduler::{cancel_task, schedule_delayed_task, schedule_repeating_task};

use crate::skills::skill_manager::SkillType;

use self::cache::SkillCache;
use self::sqlite::SkillDatabase;

// Coalesce high-concurrency dirty updates over 60 seconds; shutdown performs a durable flush.
const FLUSH_INTERVAL_TICKS: u64 = 20 * 60;
// Spread each autosave over consecutive ticks so one batch cannot stall queued plugin events.
const PLAYERS_PER_BATCH: usize = 32;
// Fsync only every fifth autosave, bounding what a crash can lose to about five minutes.
const AUTOSAVES_PER_SYNC: u32 = 5;

pub(crate) type SkillKey = (u128, SkillType);
pub(super) type PlayerSkills = [Progress; SkillType::COUNT];
pub(super) type FlushRow = (u128, SkillType, Progress);
pub(super) type FlushBatch = Vec<FlushRow>;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Progress {
    pub(crate) level: u32,
    pub(crate) experience: u32,
}

impl Default for Progress {
    fn default() -> Self {
        Self {
            level: 1,
            experience: 0,
        }
    }
}

#[derive(Default)]
struct Autosave {
    repeating_task: Option<u32>,
    batch_task: Option<u32>,
    /// Dirty players the current autosave has yet to write.
    queue: Vec<u128>,
    autosaves_since_sync: u32,
    /// Whether redb holds commits that a crash would lose.
    unsynced: bool,
}

pub(crate) struct SkillStorage {
    database: SkillDatabase,
    cache: Mutex<SkillCache>,
    autosave: Mutex<Autosave>,
}

impl SkillStorage {
    pub(crate) fn open(directory: &Path) -> Result<Self> {
        let database = SkillDatabase::open(directory)?;
        Ok(Self {
            database,
            cache: Mutex::new(SkillCache::default()),
            autosave: Mutex::new(Autosave::default()),
        })
    }

    pub(crate) fn player_joined(&self, uuid: u128) -> Result<()> {
        let already_loaded = self
            .cache
            .lock()
            .expect("skill cache lock")
            .mark_online(uuid);
        if already_loaded {
            return Ok(());
        }

        // Filesystem calls can yield to the host while the cache remains accessible.
        let loaded = self.database.load_player(uuid)?;
        self.cache
            .lock()
            .expect("skill cache lock")
            .finish_load(uuid, loaded);
        Ok(())
    }

    pub(crate) fn player_left(&self, uuid: u128) {
        self.cache
            .lock()
            .expect("skill cache lock")
            .mark_offline(uuid);
    }

    pub(crate) fn progress(&self, key: SkillKey) -> Result<Progress> {
        if let Some(progress) = self
            .cache
            .lock()
            .expect("skill cache lock")
            .progress_if_loaded(key)
        {
            return Ok(progress);
        }

        // Filesystem calls can yield to the host while the cache remains accessible.
        let loaded = self.database.load_player(key.0)?;
        Ok(self
            .cache
            .lock()
            .expect("skill cache lock")
            .resolve_progress_after_load(key, loaded))
    }

    pub(crate) fn update(
        &self,
        key: SkillKey,
        update: impl FnOnce(Progress) -> Progress,
    ) -> Result<(Progress, Progress)> {
        {
            let mut cache = self.cache.lock().expect("skill cache lock");
            if cache.is_loaded(key.0) {
                return Ok(cache.update_loaded(key, update));
            }
        }

        // Filesystem calls can yield to the host while the cache remains accessible.
        let loaded = self.database.load_player(key.0)?;
        Ok(self
            .cache
            .lock()
            .expect("skill cache lock")
            .update_after_load(key, loaded, update))
    }

    pub(crate) fn schedule_autosave(self: &Arc<Self>) {
        let storage = Arc::downgrade(self);
        let task_id =
            schedule_repeating_task(FLUSH_INTERVAL_TICKS, FLUSH_INTERVAL_TICKS, move |_| {
                let storage = storage.clone();
                async move {
                    if let Some(storage) = storage.upgrade() {
                        storage.begin_autosave();
                        storage.run_autosave_batch();
                    }
                }
            });
        let previous = self.lock_autosave().repeating_task.replace(task_id);
        if let Some(previous) = previous {
            cancel_task(previous);
        }
    }

    fn run_autosave_batch(self: &Arc<Self>) {
        match self.flush_next_batch() {
            Ok(true) => self.schedule_next_batch(),
            Ok(false) => {}
            Err(error) => tracing::error!("Failed to save skill experience: {error}"),
        }
    }

    fn schedule_next_batch(self: &Arc<Self>) {
        let storage = Arc::downgrade(self);
        let task_id = schedule_delayed_task(1, move |_| async move {
            if let Some(storage) = storage.upgrade() {
                storage.lock_autosave().batch_task = None;
                storage.run_autosave_batch();
            }
        });
        let previous = self.lock_autosave().batch_task.replace(task_id);
        if let Some(previous) = previous {
            cancel_task(previous);
        }
    }

    /// Queues the currently dirty players. Players dirtied later wait for the next autosave, so
    /// constant activity cannot keep one autosave running forever.
    fn begin_autosave(&self) {
        let queue = self.cache.lock().expect("skill cache lock").dirty_players();
        let mut autosave = self.lock_autosave();
        // Anything an unfinished autosave left behind is still dirty and therefore queued again.
        autosave.queue = queue;
        autosave.autosaves_since_sync = autosave.autosaves_since_sync.saturating_add(1);
    }

    /// Writes the next queued players and reports whether more remain.
    fn flush_next_batch(&self) -> Result<bool> {
        let (players, more, sync) = {
            let mut autosave = self.lock_autosave();
            let batch_len = autosave.queue.len().min(PLAYERS_PER_BATCH);
            let rest = autosave.queue.split_off(batch_len);
            let players = mem::replace(&mut autosave.queue, rest);
            let more = !autosave.queue.is_empty();
            // Syncing with the last batch persists the whole autosave in a single fsync.
            let sync = !more && autosave.autosaves_since_sync >= AUTOSAVES_PER_SYNC;
            (players, more, sync)
        };
        let result = self.flush_players(&players, sync);
        if result.is_err() {
            // Unwritten players stay dirty; retry them on the next autosave instead of every tick.
            self.lock_autosave().queue.clear();
        }
        result.map(|()| more)
    }

    fn flush_players(&self, players: &[u128], sync: bool) -> Result<()> {
        let batch = self
            .cache
            .lock()
            .expect("skill cache lock")
            .begin_flush(players);
        let Some(batch) = batch else {
            return Ok(());
        };

        // Filesystem calls can yield to the host while the cache remains accessible.
        let sync = sync && (!batch.is_empty() || self.lock_autosave().unsynced);
        let result = if sync {
            self.database.commit_durable(&batch)
        } else {
            self.database.commit(&batch)
        };
        self.cache
            .lock()
            .expect("skill cache lock")
            .finish_flush(result.is_ok());
        if result.is_ok() {
            let mut autosave = self.lock_autosave();
            if sync {
                autosave.unsynced = false;
                autosave.autosaves_since_sync = 0;
            } else if !batch.is_empty() {
                autosave.unsynced = true;
            }
        }
        result
    }

    pub(crate) fn shutdown(&self) -> Result<()> {
        let autosave = mem::take(&mut *self.lock_autosave());
        for task_id in [autosave.repeating_task, autosave.batch_task]
            .into_iter()
            .flatten()
        {
            cancel_task(task_id);
        }
        // Pumpkin drains guest callbacks before invoking on_unload.
        let pending = self.cache.lock().expect("skill cache lock").take_pending();
        self.database.commit_durable(&pending)
    }

    fn lock_autosave(&self) -> MutexGuard<'_, Autosave> {
        self.autosave.lock().expect("skill autosave lock")
    }

    /// Writes every dirty player at once, without syncing.
    #[cfg(test)]
    pub(crate) fn flush_pending(&self) -> Result<()> {
        let players = self.cache.lock().expect("skill cache lock").dirty_players();
        self.flush_players(&players, false)
    }

    #[cfg(test)]
    pub(crate) fn persisted_progress(&self, (uuid, skill): SkillKey) -> Result<Progress> {
        Ok(self.database.load_player(uuid)?[skill.index()])
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;

    fn temp_dir(label: &str) -> PathBuf {
        let timestamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
        let directory = std::env::temp_dir().join(format!(
            "rummo-storage-{label}-{}-{}",
            std::process::id(),
            timestamp.as_nanos()
        ));
        fs::create_dir(&directory).unwrap();
        directory
    }

    #[test]
    fn evicts_offline_player_after_flush_and_reloads_on_rejoin() {
        let directory = temp_dir("evict-reload");
        let key = (42, SkillType::Mining);
        let progress = Progress {
            level: 6,
            experience: 35,
        };

        let storage = SkillStorage::open(&directory).unwrap();
        storage.player_joined(42).unwrap();
        assert!(storage.cache.lock().unwrap().is_loaded(42));
        storage.update(key, |_| progress).unwrap();
        storage.player_left(42);
        assert!(storage.cache.lock().unwrap().is_loaded(42));

        storage.flush_pending().unwrap();
        assert!(!storage.cache.lock().unwrap().is_loaded(42));
        // Reuses the open handle to reload an evicted player without reopening the file.
        assert_eq!(storage.progress(key).unwrap(), progress);
        drop(storage);

        // Reopening does not preload historical offline players.
        let reopened = SkillStorage::open(&directory).unwrap();
        assert!(!reopened.cache.lock().unwrap().is_loaded(42));
        reopened.player_joined(42).unwrap();
        assert!(reopened.cache.lock().unwrap().is_loaded(42));
        assert_eq!(reopened.progress(key).unwrap(), progress);

        // Clean offline player is evicted immediately.
        reopened.player_left(42);
        assert!(!reopened.cache.lock().unwrap().is_loaded(42));
        drop(reopened);

        fs::remove_file(directory.join("skills.redb")).unwrap();
        fs::remove_dir(directory).unwrap();
    }

    #[test]
    fn loads_only_requested_player_including_max_uuid() {
        let directory = temp_dir("per-player-range");
        let first = Progress {
            level: 2,
            experience: 11,
        };
        let second = Progress {
            level: 7,
            experience: 22,
        };
        let max_progress = Progress {
            level: 9,
            experience: 33,
        };

        let storage = SkillStorage::open(&directory).unwrap();
        storage.update((1, SkillType::Mining), |_| first).unwrap();
        storage.update((2, SkillType::Axes), |_| second).unwrap();
        storage
            .update((u128::MAX, SkillType::Swords), |_| max_progress)
            .unwrap();
        storage.flush_pending().unwrap();
        drop(storage);

        let reopened = SkillStorage::open(&directory).unwrap();
        reopened.player_joined(2).unwrap();
        assert!(reopened.cache.lock().unwrap().is_loaded(2));
        assert!(!reopened.cache.lock().unwrap().is_loaded(1));
        assert!(!reopened.cache.lock().unwrap().is_loaded(u128::MAX));
        assert_eq!(reopened.progress((2, SkillType::Axes)).unwrap(), second);
        assert_eq!(
            reopened.progress((2, SkillType::Mining)).unwrap(),
            Progress::default()
        );
        assert_eq!(
            reopened.progress((u128::MAX, SkillType::Swords)).unwrap(),
            max_progress
        );
        assert!(!reopened.cache.lock().unwrap().is_loaded(u128::MAX));
        drop(reopened);

        fs::remove_file(directory.join("skills.redb")).unwrap();
        fs::remove_dir(directory).unwrap();
    }

    #[test]
    fn keeps_database_open_across_flushes_and_reads() {
        let directory = temp_dir("reuse-handle");
        let key = (7, SkillType::Mining);
        let first = Progress {
            level: 2,
            experience: 10,
        };
        let second = Progress {
            level: 3,
            experience: 25,
        };

        let storage = SkillStorage::open(&directory).unwrap();
        // Holding the database open prevents a second exclusive open until dropped.
        assert!(SkillStorage::open(&directory).is_err());

        storage.update(key, |_| first).unwrap();
        storage.flush_pending().unwrap();
        assert_eq!(storage.persisted_progress(key).unwrap(), first);

        storage.update(key, |_| second).unwrap();
        storage.flush_pending().unwrap();
        assert_eq!(storage.persisted_progress(key).unwrap(), second);
        // Shutdown durably flushes earlier non-durable commits even with no pending rows left.
        storage.shutdown().unwrap();
        drop(storage);

        let reopened = SkillStorage::open(&directory).unwrap();
        assert_eq!(reopened.progress(key).unwrap(), second);
        drop(reopened);

        fs::remove_file(directory.join("skills.redb")).unwrap();
        fs::remove_dir(directory).unwrap();
    }

    /// Runs one autosave to completion and returns how many batches it took.
    fn autosave(storage: &SkillStorage) -> usize {
        storage.begin_autosave();
        let mut batches = 1;
        while storage.flush_next_batch().unwrap() {
            batches += 1;
        }
        batches
    }

    /// Reads progress from a copy of the live file, which holds only what a crash would leave.
    fn progress_after_crash(directory: &Path, key: SkillKey) -> Progress {
        let crashed = temp_dir("crash-copy");
        fs::copy(directory.join("skills.redb"), crashed.join("skills.redb")).unwrap();
        let storage = SkillStorage::open(&crashed).unwrap();
        let progress = storage.persisted_progress(key).unwrap();
        drop(storage);
        fs::remove_dir_all(crashed).unwrap();
        progress
    }

    #[test]
    fn autosave_splits_dirty_players_into_batches() {
        let directory = temp_dir("batches");
        let storage = SkillStorage::open(&directory).unwrap();
        let progress = Progress {
            level: 2,
            experience: 1,
        };
        let players = PLAYERS_PER_BATCH as u128 * 2 + 1;
        for player in 1..=players {
            storage
                .update((player, SkillType::Mining), |_| progress)
                .unwrap();
        }

        storage.begin_autosave();
        assert!(storage.flush_next_batch().unwrap());
        // Players dirtied mid-autosave wait for the next one instead of extending this one.
        let late = (players + 1, SkillType::Mining);
        storage.update(late, |_| progress).unwrap();
        assert!(storage.flush_next_batch().unwrap());
        assert!(!storage.flush_next_batch().unwrap());
        for player in 1..=players {
            let key = (player, SkillType::Mining);
            assert_eq!(storage.persisted_progress(key).unwrap(), progress);
        }
        assert_eq!(
            storage.persisted_progress(late).unwrap(),
            Progress::default()
        );

        assert_eq!(autosave(&storage), 1);
        assert_eq!(storage.persisted_progress(late).unwrap(), progress);
        drop(storage);
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn periodic_sync_survives_a_crash() {
        let directory = temp_dir("sync");
        let storage = SkillStorage::open(&directory).unwrap();
        let key = (1, SkillType::Mining);
        let progress = Progress {
            level: 4,
            experience: 9,
        };
        // More players than one batch, so the sync must also cover earlier unsynced batches.
        for player in 1..=PLAYERS_PER_BATCH as u128 + 1 {
            storage
                .update((player, SkillType::Mining), |_| progress)
                .unwrap();
        }

        for _ in 1..AUTOSAVES_PER_SYNC {
            autosave(&storage);
        }
        assert_eq!(progress_after_crash(&directory, key), Progress::default());

        // Nothing is dirty any more, yet the due sync still persists the earlier autosaves.
        autosave(&storage);
        assert_eq!(progress_after_crash(&directory, key), progress);
        assert!(!storage.lock_autosave().unsynced);
        drop(storage);
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    #[ignore]
    #[allow(clippy::print_stdout)]
    fn bench_300ccu_storage_and_redb() {
        use std::hint::black_box;
        use std::time::Instant;

        let directory = temp_dir("bench-300ccu");
        let storage = SkillStorage::open(&directory).unwrap();
        let all_skills = SkillType::ALL;

        for player in 1u128..=300 {
            storage.player_joined(player).unwrap();
            for (idx, &skill) in all_skills.iter().enumerate() {
                storage
                    .update((player, skill), |_| Progress {
                        level: (idx as u32 % 50) + 1,
                        experience: 100,
                    })
                    .unwrap();
            }
        }
        storage.flush_pending().unwrap();
        drop(storage);

        let storage = SkillStorage::open(&directory).unwrap();
        let t_join = Instant::now();
        for player in 1u128..=300 {
            storage.player_joined(player).unwrap();
        }
        let join_elapsed = t_join.elapsed();

        let t_hot = Instant::now();
        let mut acc = 0u64;
        for iter in 0u32..100_000 {
            let player = u128::from((iter % 300) + 1);
            let skill = all_skills[(iter as usize) % all_skills.len()];
            let (_, after) = storage
                .update((player, skill), |p| Progress {
                    level: p.level,
                    experience: p.experience.wrapping_add(1),
                })
                .unwrap();
            let read = storage.progress((player, skill)).unwrap();
            acc = acc.wrapping_add(u64::from(after.experience + read.level));
        }
        black_box(acc);
        let hot_elapsed = t_hot.elapsed();

        let t_flush = Instant::now();
        for round in 0u32..10 {
            for player in 1u128..=300 {
                for &skill in &all_skills[..5] {
                    storage
                        .update((player, skill), |p| Progress {
                            level: p.level,
                            experience: p.experience + round + 1,
                        })
                        .unwrap();
                }
            }
            storage.flush_pending().unwrap();
        }
        let flush_elapsed = t_flush.elapsed();

        let mut plain_batches = Vec::new();
        let mut sync_batches = Vec::new();
        for round in 0u32..20 {
            for player in 1u128..=300 {
                for &skill in &all_skills[..5] {
                    storage
                        .update((player, skill), |p| Progress {
                            level: p.level,
                            experience: p.experience + round + 1,
                        })
                        .unwrap();
                }
            }
            storage.begin_autosave();
            loop {
                let started = Instant::now();
                let more = storage.flush_next_batch().unwrap();
                let synced = !storage.lock_autosave().unsynced;
                if synced {
                    sync_batches.push(started.elapsed());
                } else {
                    plain_batches.push(started.elapsed());
                }
                if !more {
                    break;
                }
            }
        }
        plain_batches.sort_unstable();
        sync_batches.sort_unstable();
        drop(storage);

        println!(
            "[BENCH] storage_300ccu: join_300={:?}, 100k_update+read={:?}, 10x_1500row_flush={:?}",
            join_elapsed, hot_elapsed, flush_elapsed
        );
        println!(
            "[BENCH] autosave_batch: plain median={:?} max={:?}, sync median={:?} max={:?}",
            plain_batches[plain_batches.len() / 2],
            plain_batches[plain_batches.len() - 1],
            sync_batches[sync_batches.len() / 2],
            sync_batches[sync_batches.len() - 1]
        );

        fs::remove_file(directory.join("skills.redb")).unwrap();
        fs::remove_dir(directory).unwrap();
    }
}
