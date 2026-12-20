use std::mem;

use crate::fast_hash::FxHashMap;
use crate::skills::skill_manager::SkillType;

use super::{FlushBatch, PlayerSkills, Progress, SkillKey};

#[derive(Default)]
pub(super) struct SkillCache {
    players: FxHashMap<u128, PlayerSkills>,
    online: crate::fast_hash::FxHashSet<u128>,
    /// Per-player bitmask of dirty `SkillType` slots waiting to be flushed.
    pending: FxHashMap<u128, u16>,
    /// Per-player dirty bitmasks currently being written to disk.
    in_flight: FxHashMap<u128, u16>,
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

    #[inline]
    pub(super) fn is_loaded(&self, uuid: u128) -> bool {
        self.players.contains_key(&uuid)
    }

    #[inline]
    pub(super) fn progress_if_loaded(&self, (uuid, skill): SkillKey) -> Option<Progress> {
        self.players.get(&uuid).map(|skills| skills[skill.index()])
    }

    pub(super) fn resolve_progress_after_load(
        &mut self,
        (uuid, skill): SkillKey,
        loaded: PlayerSkills,
    ) -> Progress {
        if let Some(skills) = self.players.get(&uuid) {
            return skills[skill.index()];
        }
        let progress = loaded[skill.index()];
        if self.online.contains(&uuid) {
            self.players.insert(uuid, loaded);
        }
        progress
    }

    #[inline]
    pub(super) fn update_loaded(
        &mut self,
        (uuid, skill): SkillKey,
        update: impl FnOnce(Progress) -> Progress,
    ) -> (Progress, Progress) {
        let skills = self
            .players
            .entry(uuid)
            .or_insert([Progress::default(); SkillType::COUNT]);
        let idx = skill.index();
        let previous = skills[idx];
        let progress = update(previous);
        if progress != previous {
            skills[idx] = progress;
            *self.pending.entry(uuid).or_insert(0) |= skill.bit();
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
        let idx = skill.index();
        let previous = loaded[idx];
        let progress = update(previous);
        if progress != previous {
            loaded[idx] = progress;
            self.players.insert(uuid, loaded);
            *self.pending.entry(uuid).or_insert(0) |= skill.bit();
        } else if self.online.contains(&uuid) {
            self.players.insert(uuid, loaded);
        }
        (previous, progress)
    }

    pub(super) fn begin_flush(&mut self) -> Option<FlushBatch> {
        if self.flushing || self.pending.is_empty() {
            return None;
        }
        self.flushing = true;
        let pending = mem::take(&mut self.pending);
        let batch = self.build_sorted_batch(&pending);
        self.in_flight = pending;
        Some(batch)
    }

    pub(super) fn finish_flush(&mut self, committed: bool) {
        self.flushing = false;
        let in_flight = mem::take(&mut self.in_flight);
        if !committed {
            for (uuid, mask) in in_flight {
                *self.pending.entry(uuid).or_insert(0) |= mask;
            }
            return;
        }
        for uuid in in_flight.into_keys() {
            self.evict_if_reclaimable(uuid);
        }
    }

    pub(super) fn take_pending(&mut self) -> FlushBatch {
        let pending = mem::take(&mut self.pending);
        self.build_sorted_batch(&pending)
    }

    fn build_sorted_batch(&self, dirty: &FxHashMap<u128, u16>) -> FlushBatch {
        let mut rows = Vec::with_capacity(dirty.len().saturating_mul(2));
        for (&uuid, &mask) in dirty {
            let Some(skills) = self.players.get(&uuid) else {
                continue;
            };
            let mut bits = mask;
            while bits != 0 {
                let idx = bits.trailing_zeros() as usize;
                bits &= bits - 1;
                if let Some(&skill) = SkillType::ALL.get(idx) {
                    rows.push((uuid, skill, skills[idx]));
                }
            }
        }
        // Sort in redb's B-tree key order `(uuid, skill_id)` to maximize cache locality during commit.
        rows.sort_unstable_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.id().cmp(b.1.id())));
        rows
    }

    fn evict_if_reclaimable(&mut self, uuid: u128) {
        if !self.online.contains(&uuid)
            && !self.pending.contains_key(&uuid)
            && !self.in_flight.contains_key(&uuid)
        {
            self.players.remove(&uuid);
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::skills::skill_manager::SkillType;

    use super::*;

    fn pending_progress(rows: &FlushBatch, (uuid, skill): SkillKey) -> Option<Progress> {
        rows.iter()
            .find_map(|&(u, s, p)| (u == uuid && s == skill).then_some(p))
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
        cache.finish_load(1, [Progress::default(); SkillType::COUNT]);
        cache.update_loaded(key, |_| first);
        let _batch = cache.begin_flush().unwrap();
        assert!(cache.begin_flush().is_none());
        cache.finish_flush(false);
        let retry = cache.begin_flush().unwrap();
        assert_eq!(pending_progress(&retry, key), Some(first));

        cache.update_loaded(key, |_| newer);
        cache.finish_flush(false);
        let retry = cache.begin_flush().unwrap();
        assert_eq!(pending_progress(&retry, key), Some(newer));

        cache.update_loaded(key, |_| first);
        cache.finish_flush(true);
        assert_eq!(pending_progress(&cache.take_pending(), key), Some(first));
    }

    #[test]
    fn evicts_clean_offline_player_immediately() {
        let mut cache = SkillCache::default();
        assert!(!cache.mark_online(1));
        cache.finish_load(1, [Progress::default(); SkillType::COUNT]);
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
        cache.finish_load(1, [Progress::default(); SkillType::COUNT]);
        cache.update_loaded(key, |_| progress);
        cache.mark_offline(1);
        assert!(cache.is_loaded(1));

        let _batch = cache.begin_flush().unwrap();
        cache.finish_flush(false);
        assert!(cache.is_loaded(1));

        let retry = cache.begin_flush().unwrap();
        assert_eq!(pending_progress(&retry, key), Some(progress));
        cache.finish_flush(true);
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
        cache.finish_load(1, [Progress::default(); SkillType::COUNT]);
        cache.update_loaded(key, |_| progress);

        let _batch = cache.begin_flush().unwrap();
        cache.mark_offline(1);
        assert!(cache.is_loaded(1));

        cache.finish_flush(false);
        assert!(cache.is_loaded(1));

        let _retry = cache.begin_flush().unwrap();
        cache.finish_flush(true);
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
        cache.finish_load(1, [Progress::default(); SkillType::COUNT]);
        cache.update_loaded(key, |_| first);

        let _first_batch = cache.begin_flush().unwrap();
        cache.update_loaded(key, |_| second);
        cache.mark_offline(1);
        assert!(cache.is_loaded(1));

        cache.finish_flush(true);
        assert!(cache.is_loaded(1));
        assert_eq!(cache.progress_if_loaded(key), Some(second));

        let second_batch = cache.begin_flush().unwrap();
        assert_eq!(pending_progress(&second_batch, key), Some(second));
        cache.finish_flush(true);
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
        cache.finish_load(1, [Progress::default(); SkillType::COUNT]);
        cache.update_loaded(key, |_| progress);
        cache.mark_offline(1);

        let _batch = cache.begin_flush().unwrap();
        assert!(cache.mark_online(1));
        cache.finish_flush(true);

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
        let mut loaded = [Progress::default(); SkillType::COUNT];
        loaded[SkillType::Mining.index()] = saved;

        // Player leaves while initial join load is yielding.
        assert!(!cache.mark_online(1));
        cache.mark_offline(1);
        cache.finish_load(1, loaded);
        assert!(!cache.is_loaded(1));

        // Offline read returns persisted value without retaining a cache entry.
        assert_eq!(cache.resolve_progress_after_load(key, loaded), saved);
        assert!(!cache.is_loaded(1));

        // Offline no-op update does not retain a cache entry.
        assert_eq!(cache.update_after_load(key, loaded, |p| p), (saved, saved));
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
        let _batch = cache.begin_flush().unwrap();
        cache.finish_flush(true);
        assert!(!cache.is_loaded(1));
    }
}
