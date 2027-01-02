use std::mem;

use crate::fast_hash::FxHashMap;
use crate::skills::skill_manager::{SkillMask, SkillType};

use super::{FlushBatch, PlayerSkills, Progress, SkillKey};

#[derive(Default)]
pub(super) struct SkillCache {
    players: FxHashMap<u128, PlayerSkills>,
    online: crate::fast_hash::FxHashSet<u128>,
    /// Per-player bitmask of dirty `SkillType` slots waiting to be flushed.
    pending: FxHashMap<u128, SkillMask>,
    /// Per-player dirty bitmasks currently being written to disk.
    in_flight: FxHashMap<u128, SkillMask>,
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

    /// Players with unflushed progress, in redb key order so consecutive batches touch nearby pages.
    pub(super) fn dirty_players(&self) -> Vec<u128> {
        let mut players: Vec<u128> = self.pending.keys().copied().collect();
        players.sort_unstable();
        players
    }

    /// Moves the dirty rows of `players` in flight, or returns `None` while another flush is running.
    pub(super) fn begin_flush(&mut self, players: &[u128]) -> Option<FlushBatch> {
        if self.flushing {
            return None;
        }
        self.flushing = true;
        let in_flight = players
            .iter()
            .filter_map(|uuid| self.pending.remove_entry(uuid))
            .collect();
        let batch = self.build_sorted_batch(&in_flight);
        self.in_flight = in_flight;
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

    fn build_sorted_batch(&self, dirty: &FxHashMap<u128, SkillMask>) -> FlushBatch {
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
        let _batch = cache.begin_flush(&[1]).unwrap();
        assert!(cache.begin_flush(&[1]).is_none());
        cache.finish_flush(false);
        let retry = cache.begin_flush(&[1]).unwrap();
        assert_eq!(pending_progress(&retry, key), Some(first));

        cache.update_loaded(key, |_| newer);
        cache.finish_flush(false);
        let retry = cache.begin_flush(&[1]).unwrap();
        assert_eq!(pending_progress(&retry, key), Some(newer));

        cache.update_loaded(key, |_| first);
        cache.finish_flush(true);
        assert_eq!(pending_progress(&cache.take_pending(), key), Some(first));
    }

    #[test]
    fn flushes_only_the_requested_players() {
        let mut cache = SkillCache::default();
        let progress = Progress {
            level: 3,
            experience: 1,
        };
        for uuid in [3, 1, 2] {
            cache.mark_online(uuid);
            cache.finish_load(uuid, [Progress::default(); SkillType::COUNT]);
            cache.update_loaded((uuid, SkillType::Mining), |_| progress);
        }
        assert_eq!(cache.dirty_players(), [1, 2, 3]);

        let batch = cache.begin_flush(&[1, 2]).unwrap();
        assert_eq!(batch.iter().map(|row| row.0).collect::<Vec<_>>(), [1, 2]);
        assert_eq!(cache.dirty_players(), [3]);

        // A failed batch rejoins the players that were never attempted.
        cache.finish_flush(false);
        assert_eq!(cache.dirty_players(), [1, 2, 3]);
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

        let _batch = cache.begin_flush(&[1]).unwrap();
        cache.finish_flush(false);
        assert!(cache.is_loaded(1));

        let retry = cache.begin_flush(&[1]).unwrap();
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

        let _batch = cache.begin_flush(&[1]).unwrap();
        cache.mark_offline(1);
        assert!(cache.is_loaded(1));

        cache.finish_flush(false);
        assert!(cache.is_loaded(1));

        let _retry = cache.begin_flush(&[1]).unwrap();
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

        let _first_batch = cache.begin_flush(&[1]).unwrap();
        cache.update_loaded(key, |_| second);
        cache.mark_offline(1);
        assert!(cache.is_loaded(1));

        cache.finish_flush(true);
        assert!(cache.is_loaded(1));
        assert_eq!(cache.progress_if_loaded(key), Some(second));

        let second_batch = cache.begin_flush(&[1]).unwrap();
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

        let _batch = cache.begin_flush(&[1]).unwrap();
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
        let _batch = cache.begin_flush(&[1]).unwrap();
        cache.finish_flush(true);
        assert!(!cache.is_loaded(1));
    }

    #[test]
    fn flushes_all_skills_in_sorted_order_including_highest_bit() {
        let mut cache = SkillCache::default();
        cache.mark_online(1);
        cache.finish_load(1, [Progress::default(); SkillType::COUNT]);

        for (idx, &skill) in SkillType::ALL.iter().enumerate() {
            cache.update_loaded((1, skill), |_| Progress {
                level: (idx as u32) + 2,
                experience: (idx as u32) * 10,
            });
        }

        let batch = cache.begin_flush(&[1]).unwrap();
        assert_eq!(batch.len(), SkillType::COUNT);
        assert!(batch.windows(2).all(|pair| pair[0].1.id() < pair[1].1.id()));
        for (idx, &skill) in SkillType::ALL.iter().enumerate() {
            assert_eq!(
                pending_progress(&batch, (1, skill)),
                Some(Progress {
                    level: (idx as u32) + 2,
                    experience: (idx as u32) * 10,
                })
            );
        }
        cache.finish_flush(true);
        assert!(cache.dirty_players().is_empty());
    }

    #[test]
    fn merges_failed_flush_mask_with_newly_dirtied_skills() {
        let mut cache = SkillCache::default();
        cache.mark_online(1);
        cache.finish_load(1, [Progress::default(); SkillType::COUNT]);

        let mining = Progress {
            level: 2,
            experience: 10,
        };
        let tridents = Progress {
            level: 5,
            experience: 40,
        };
        let axes = Progress {
            level: 3,
            experience: 20,
        };

        cache.update_loaded((1, SkillType::Mining), |_| mining);
        cache.update_loaded((1, SkillType::Tridents), |_| tridents);
        let first = cache.begin_flush(&[1]).unwrap();
        assert_eq!(first.len(), 2);

        cache.update_loaded((1, SkillType::Axes), |_| axes);
        cache.finish_flush(false);

        let retry = cache.begin_flush(&[1]).unwrap();
        assert_eq!(retry.len(), 3);
        assert_eq!(pending_progress(&retry, (1, SkillType::Axes)), Some(axes));
        assert_eq!(
            pending_progress(&retry, (1, SkillType::Mining)),
            Some(mining)
        );
        assert_eq!(
            pending_progress(&retry, (1, SkillType::Tridents)),
            Some(tridents)
        );
    }
}
