mod cache;
mod sqlite;

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

use pumpkin_plugin_api::Result;
use pumpkin_plugin_api::scheduler::schedule_repeating_task;

use crate::skills::skill_manager::SkillType;

use self::cache::SkillCache;
use self::sqlite::SkillDatabase;

const FLUSH_INTERVAL_TICKS: u64 = 20 * 30;

pub(crate) type SkillKey = (u128, SkillType);
pub(super) type PlayerSkills = HashMap<SkillType, Progress>;
type SkillRows = HashMap<u128, PlayerSkills>;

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

pub(crate) struct SkillStorage {
    database: SkillDatabase,
    cache: Mutex<SkillCache>,
}

impl SkillStorage {
    pub(crate) fn open(directory: &Path) -> Result<Self> {
        let database = SkillDatabase::open(directory)?;
        Ok(Self {
            database,
            cache: Mutex::new(SkillCache::default()),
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
        schedule_repeating_task(FLUSH_INTERVAL_TICKS, FLUSH_INTERVAL_TICKS, move |_| {
            let storage = storage.clone();
            async move {
                if let Some(storage) = storage.upgrade()
                    && let Err(error) = storage.flush_pending()
                {
                    tracing::error!("Failed to save skill experience: {error}");
                }
            }
        });
    }

    pub(crate) fn flush_pending(&self) -> Result<()> {
        let batch = self.cache.lock().expect("skill cache lock").begin_flush();
        let Some(batch) = batch else {
            return Ok(());
        };

        // Filesystem calls can yield to the host while the cache remains accessible.
        let result = self.database.commit(&batch);
        self.cache
            .lock()
            .expect("skill cache lock")
            .finish_flush(batch, result.is_ok());
        result
    }

    pub(crate) fn shutdown(&self) -> Result<()> {
        // Pumpkin drains guest callbacks before invoking on_unload.
        let pending = self.cache.lock().expect("skill cache lock").take_pending();
        self.database.commit_durable(&pending)
    }

    #[cfg(test)]
    pub(crate) fn persisted_progress(&self, (uuid, skill): SkillKey) -> Result<Progress> {
        Ok(self
            .database
            .load_player(uuid)?
            .get(&skill)
            .copied()
            .unwrap_or_default())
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
}
