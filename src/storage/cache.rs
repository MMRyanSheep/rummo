use std::collections::HashSet;
use std::mem;

use super::{PlayerSkills, Progress, SkillKey, SkillRows};

#[derive(Default)]
pub(super) struct SkillCache {
    players: SkillRows,
    online: HashSet<u128>,
    pending: SkillRows,
    in_flight_players: HashSet<u128>,
    flushing: bool,
}

impl SkillCache {
    /// Marks a player online and reports whether their skills are already cached.
    pub(super) fn mark_online(&mut self, uuid: u128) -> bool {
        self.online.insert(uuid);
        self.players.contains_key(&uuid)
    }

    pub(super) fn finish_load(&mut self, uuid: u128, loaded: PlayerSkills) {
        if self.online.contains(&uuid) {
            self.players.entry(uuid).or_insert(loaded);
        }
    }

    pub(super) fn mark_offline(&mut self, uuid: u128) {
        self.online.remove(&uuid);
        self.evict_if_reclaimable(uuid);
    }

    pub(super) fn is_loaded(&self, uuid: u128) -> bool {
        self.players.contains_key(&uuid)
    }

    pub(super) fn progress_if_loaded(&self, (uuid, skill): SkillKey) -> Option<Progress> {
        self.players
            .get(&uuid)
            .map(|skills| skills.get(&skill).copied().unwrap_or_default())
    }

    pub(super) fn resolve_progress_after_load(
        &mut self,
        (uuid, skill): SkillKey,
        loaded: PlayerSkills,
    ) -> Progress {
        if let Some(skills) = self.players.get(&uuid) {
            return skills.get(&skill).copied().unwrap_or_default();
        }
        let progress = loaded.get(&skill).copied().unwrap_or_default();
        if self.online.contains(&uuid) {
            self.players.insert(uuid, loaded);
        }
        progress
    }

    pub(super) fn update_loaded(
        &mut self,
        (uuid, skill): SkillKey,
        update: impl FnOnce(Progress) -> Progress,
    ) -> (Progress, Progress) {
        let skills = self.players.entry(uuid).or_default();
        let previous = skills.get(&skill).copied().unwrap_or_default();
        let progress = update(previous);
        if progress != previous {
            skills.insert(skill, progress);
            self.pending
                .entry(uuid)
                .or_default()
                .insert(skill, progress);
        }
        (previous, progress)
    }

    pub(super) fn update_after_load(
        &mut self,
        (uuid, skill): SkillKey,
        mut loaded: PlayerSkills,
        update: impl FnOnce(Progress) -> Progress,
    ) -> (Progress, Progress) {
        if self.players.contains_key(&uuid) {
            return self.update_loaded((uuid, skill), update);
        }
        let previous = loaded.get(&skill).copied().unwrap_or_default();
        let progress = update(previous);
        if progress != previous {
            loaded.insert(skill, progress);
            self.players.insert(uuid, loaded);
            self.pending
                .entry(uuid)
                .or_default()
                .insert(skill, progress);
        } else if self.online.contains(&uuid) {
            self.players.insert(uuid, loaded);
        }
        (previous, progress)
    }

    pub(super) fn begin_flush(&mut self) -> Option<SkillRows> {
        if self.flushing || self.pending.is_empty() {
            return None;
        }
        self.flushing = true;
        let batch = mem::take(&mut self.pending);
        self.in_flight_players = batch.keys().copied().collect();
        Some(batch)
    }

    pub(super) fn finish_flush(&mut self, batch: SkillRows, committed: bool) {
        self.flushing = false;
        self.in_flight_players.clear();
        if !committed {
            for (uuid, skills) in batch {
                let pending_skills = self.pending.entry(uuid).or_default();
                for (skill, progress) in skills {
                    pending_skills.entry(skill).or_insert(progress);
                }
            }
            return;
        }
        for uuid in batch.into_keys() {
            self.evict_if_reclaimable(uuid);
        }
    }

    pub(super) fn take_pending(&mut self) -> SkillRows {
        mem::take(&mut self.pending)
    }

    fn evict_if_reclaimable(&mut self, uuid: u128) {
        if !self.online.contains(&uuid)
            && !self.pending.contains_key(&uuid)
            && !self.in_flight_players.contains(&uuid)
        {
            self.players.remove(&uuid);
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::skills::skill_manager::SkillType;

    use super::*;

    fn pending_progress(rows: &SkillRows, (uuid, skill): SkillKey) -> Option<Progress> {
        rows.get(&uuid)
            .and_then(|skills| skills.get(&skill).copied())
    }

    #[test]
    fn retries_failed_batches_and_retains_newer_progress() {
        let mut cache = SkillCache::default();
        let key = (1, SkillType::Mining);
        let first = Progress {
            level: 2,
            experience: 5,
        };
        let newer = Progress {
            level: 2,
            experience: 15,
        };

        cache.mark_online(1);
        cache.finish_load(1, PlayerSkills::new());
        cache.update_loaded(key, |_| first);
        let batch = cache.begin_flush().unwrap();
        assert!(cache.begin_flush().is_none());
        cache.finish_flush(batch, false);
        let retry = cache.begin_flush().unwrap();
        assert_eq!(pending_progress(&retry, key), Some(first));

        cache.update_loaded(key, |_| newer);
        cache.finish_flush(retry, false);
        let retry = cache.begin_flush().unwrap();
        assert_eq!(pending_progress(&retry, key), Some(newer));

        cache.update_loaded(key, |_| first);
        cache.finish_flush(retry, true);
        assert_eq!(pending_progress(&cache.take_pending(), key), Some(first));
    }

    #[test]
    fn evicts_clean_offline_player_immediately() {
        let mut cache = SkillCache::default();
        assert!(!cache.mark_online(1));
        cache.finish_load(1, PlayerSkills::new());
        assert!(cache.is_loaded(1));

        cache.mark_offline(1);
        assert!(!cache.is_loaded(1));
    }

    #[test]
    fn evicts_dirty_offline_player_only_after_successful_flush() {
        let mut cache = SkillCache::default();
        let key = (1, SkillType::Mining);
        let progress = Progress {
            level: 4,
            experience: 12,
        };

        cache.mark_online(1);
        cache.finish_load(1, PlayerSkills::new());
        cache.update_loaded(key, |_| progress);
        cache.mark_offline(1);
        assert!(cache.is_loaded(1));

        let batch = cache.begin_flush().unwrap();
        cache.finish_flush(batch, false);
        assert!(cache.is_loaded(1));

        let retry = cache.begin_flush().unwrap();
        assert_eq!(pending_progress(&retry, key), Some(progress));
        cache.finish_flush(retry, true);
        assert!(!cache.is_loaded(1));
    }

    #[test]
    fn keeps_in_flight_offline_player_until_flush_finishes() {
        let mut cache = SkillCache::default();
        let key = (1, SkillType::Axes);
        let progress = Progress {
            level: 2,
            experience: 30,
        };

        cache.mark_online(1);
        cache.finish_load(1, PlayerSkills::new());
        cache.update_loaded(key, |_| progress);

        let batch = cache.begin_flush().unwrap();
        cache.mark_offline(1);
        assert!(cache.is_loaded(1));

        cache.finish_flush(batch, false);
        assert!(cache.is_loaded(1));

        let retry = cache.begin_flush().unwrap();
        cache.finish_flush(retry, true);
        assert!(!cache.is_loaded(1));
    }

    #[test]
    fn keeps_offline_player_when_new_updates_arrive_during_flush() {
        let mut cache = SkillCache::default();
        let key = (1, SkillType::Swords);
        let first = Progress {
            level: 2,
            experience: 10,
        };
        let second = Progress {
            level: 2,
            experience: 25,
        };

        cache.mark_online(1);
        cache.finish_load(1, PlayerSkills::new());
        cache.update_loaded(key, |_| first);

        let first_batch = cache.begin_flush().unwrap();
        cache.update_loaded(key, |_| second);
        cache.mark_offline(1);
        assert!(cache.is_loaded(1));

        cache.finish_flush(first_batch, true);
        assert!(cache.is_loaded(1));
        assert_eq!(cache.progress_if_loaded(key), Some(second));

        let second_batch = cache.begin_flush().unwrap();
        assert_eq!(pending_progress(&second_batch, key), Some(second));
        cache.finish_flush(second_batch, true);
        assert!(!cache.is_loaded(1));
    }

    #[test]
    fn retains_cache_when_offline_player_reconnects_before_flush_finishes() {
        let mut cache = SkillCache::default();
        let key = (1, SkillType::Mining);
        let progress = Progress {
            level: 3,
            experience: 7,
        };

        cache.mark_online(1);
        cache.finish_load(1, PlayerSkills::new());
        cache.update_loaded(key, |_| progress);
        cache.mark_offline(1);

        let batch = cache.begin_flush().unwrap();
        assert!(cache.mark_online(1));
        cache.finish_flush(batch, true);

        assert!(cache.is_loaded(1));
        assert_eq!(cache.progress_if_loaded(key), Some(progress));
    }

    #[test]
    fn does_not_leak_cache_for_offline_loads_or_reads() {
        let mut cache = SkillCache::default();
        let key = (1, SkillType::Mining);
        let saved = Progress {
            level: 5,
            experience: 40,
        };
        let mut loaded = PlayerSkills::new();
        loaded.insert(SkillType::Mining, saved);

        // Player leaves while initial join load is yielding.
        assert!(!cache.mark_online(1));
        cache.mark_offline(1);
        cache.finish_load(1, loaded.clone());
        assert!(!cache.is_loaded(1));

        // Offline read returns persisted value without retaining a cache entry.
        assert_eq!(
            cache.resolve_progress_after_load(key, loaded.clone()),
            saved
        );
        assert!(!cache.is_loaded(1));

        // Offline no-op update does not retain a cache entry.
        assert_eq!(
            cache.update_after_load(key, loaded.clone(), |p| p),
            (saved, saved)
        );
        assert!(!cache.is_loaded(1));

        // Offline real update stays cached only until flushed.
        let updated = Progress {
            level: 5,
            experience: 50,
        };
        assert_eq!(
            cache.update_after_load(key, loaded, |_| updated),
            (saved, updated)
        );
        assert!(cache.is_loaded(1));
        let batch = cache.begin_flush().unwrap();
        cache.finish_flush(batch, true);
        assert!(!cache.is_loaded(1));
    }
}
