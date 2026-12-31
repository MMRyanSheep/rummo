use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{LazyLock, Mutex};

use pumpkin_plugin_api::{Context, Player, Server};

use crate::fast_hash::FxHashMap;
use crate::skills::skill_manager::{player_uuid, to_pumpkin_uuid};

static ONLINE_COUNT: AtomicUsize = AtomicUsize::new(0);
static PLAYERS: LazyLock<Mutex<PlayerIndex>> = LazyLock::new(|| Mutex::new(PlayerIndex::default()));

#[derive(Default)]
struct PlayerIndex {
    by_entity_id: FxHashMap<i32, u128>,
    by_uuid: FxHashMap<u128, i32>,
}

impl PlayerIndex {
    fn insert(&mut self, entity_id: i32, uuid: u128) {
        if let Some(previous_entity_id) = self.by_uuid.insert(uuid, entity_id)
            && previous_entity_id != entity_id
            && self.by_entity_id.get(&previous_entity_id) == Some(&uuid)
        {
            self.by_entity_id.remove(&previous_entity_id);
        }
        if let Some(previous_uuid) = self.by_entity_id.insert(entity_id, uuid)
            && previous_uuid != uuid
            && self.by_uuid.get(&previous_uuid) == Some(&entity_id)
        {
            self.by_uuid.remove(&previous_uuid);
        }
    }

    fn remove(&mut self, entity_id: i32, uuid: u128) {
        if self.by_entity_id.get(&entity_id) == Some(&uuid) {
            self.by_entity_id.remove(&entity_id);
            if self.by_uuid.get(&uuid) == Some(&entity_id) {
                self.by_uuid.remove(&uuid);
            }
        }
    }

    fn uuid_for(&self, entity_id: i32) -> Option<u128> {
        self.by_entity_id.get(&entity_id).copied()
    }

    fn entity_id_for(&self, uuid: u128) -> Option<i32> {
        self.by_uuid.get(&uuid).copied()
    }

    fn len(&self) -> usize {
        self.by_entity_id.len()
    }

    fn clear(&mut self) {
        self.by_entity_id.clear();
        self.by_uuid.clear();
    }
}

fn sync_count(index: &PlayerIndex) {
    ONLINE_COUNT.store(index.len(), Ordering::Relaxed);
}

#[inline]
pub(crate) fn has_online_players() -> bool {
    ONLINE_COUNT.load(Ordering::Relaxed) > 0
}

/// Seeds the index with players already online when the plugin loads or reloads.
pub(crate) fn initialize(context: &Context) {
    let online: Vec<(i32, u128)> = context
        .get_server()
        .get_all_players()
        .into_iter()
        .map(|player| (player.as_entity().get_id() as i32, player_uuid(&player)))
        .collect();
    let mut index = PLAYERS.lock().expect("player index lock");
    index.clear();
    for (entity_id, uuid) in online {
        index.insert(entity_id, uuid);
    }
    sync_count(&index);
}

pub(crate) fn track_ids(entity_id: i32, uuid: u128) {
    let mut index = PLAYERS.lock().expect("player index lock");
    index.insert(entity_id, uuid);
    sync_count(&index);
}

pub(crate) fn untrack_ids(entity_id: i32, uuid: u128) {
    let mut index = PLAYERS.lock().expect("player index lock");
    index.remove(entity_id, uuid);
    sync_count(&index);
}

pub(crate) fn clear() {
    let mut index = PLAYERS.lock().expect("player index lock");
    index.clear();
    sync_count(&index);
}

/// Looks up an online player's UUID by entity ID in local memory without crossing Wasm.
pub(crate) fn uuid_for_entity_id(entity_id: i32) -> Option<u128> {
    if !has_online_players() {
        return None;
    }
    PLAYERS
        .lock()
        .expect("player index lock")
        .uuid_for(entity_id)
}

/// Resolves an online player and their UUID from an entity ID without scanning every online player.
pub(crate) fn get_player_with_uuid(server: &Server, entity_id: i32) -> Option<(Player, u128)> {
    let uuid = uuid_for_entity_id(entity_id)?;
    match server.get_player_by_uuid(to_pumpkin_uuid(uuid)) {
        Some(player) if player.as_entity().get_id() as i32 == entity_id => Some((player, uuid)),
        _ => {
            let mut index = PLAYERS.lock().expect("player index lock");
            index.remove(entity_id, uuid);
            sync_count(&index);
            None
        }
    }
}

/// Resolves an online player and their entity ID from a UUID without querying the host for
/// non-player or offline UUIDs.
pub(crate) fn get_player_by_uuid(server: &Server, uuid: u128) -> Option<(Player, i32)> {
    if !has_online_players() {
        return None;
    }
    let expected_entity_id = PLAYERS
        .lock()
        .expect("player index lock")
        .entity_id_for(uuid)?;
    match server.get_player_by_uuid(to_pumpkin_uuid(uuid)) {
        Some(player) => {
            let entity_id = player.as_entity().get_id() as i32;
            if entity_id != expected_entity_id {
                let mut index = PLAYERS.lock().expect("player index lock");
                index.insert(entity_id, uuid);
                sync_count(&index);
            }
            Some((player, entity_id))
        }
        None => {
            let mut index = PLAYERS.lock().expect("player index lock");
            index.remove(expected_entity_id, uuid);
            sync_count(&index);
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::PlayerIndex;

    #[test]
    fn tracks_and_removes_players_by_entity_id() {
        let mut index = PlayerIndex::default();
        assert_eq!(index.len(), 0);
        index.insert(10, 1001);
        index.insert(20, 1002);

        assert_eq!(index.len(), 2);
        assert_eq!(index.uuid_for(10), Some(1001));
        assert_eq!(index.uuid_for(20), Some(1002));
        assert_eq!(index.uuid_for(99), None);
        assert_eq!(index.entity_id_for(1001), Some(10));
        assert_eq!(index.entity_id_for(1002), Some(20));
        assert_eq!(index.entity_id_for(9999), None);

        index.remove(10, 1001);
        assert_eq!(index.len(), 1);
        assert_eq!(index.uuid_for(10), None);
        assert_eq!(index.entity_id_for(1001), None);
        assert_eq!(index.uuid_for(20), Some(1002));
        assert_eq!(index.entity_id_for(1002), Some(20));
    }

    #[test]
    fn replaces_stale_mappings_on_rejoin_or_entity_id_reuse() {
        let mut index = PlayerIndex::default();
        index.insert(10, 1001);
        // Same player rejoins with a new entity ID without a prior leave.
        index.insert(11, 1001);
        assert_eq!(index.uuid_for(10), None);
        assert_eq!(index.uuid_for(11), Some(1001));
        // A late leave for the old connection must not evict the new connection's mapping.
        index.remove(10, 1001);
        assert_eq!(index.uuid_for(11), Some(1001));
        assert_eq!(index.by_uuid.get(&1001), Some(&11));

        // Another player reuses entity ID 11 without a prior leave.
        index.insert(11, 1002);
        assert_eq!(index.uuid_for(11), Some(1002));
        // Removing the old player must not evict the new occupant of entity ID 11.
        index.remove(11, 1001);
        assert_eq!(index.uuid_for(11), Some(1002));
    }

    #[test]
    fn removes_only_matching_stale_entry_and_clears_all() {
        let mut index = PlayerIndex::default();
        index.insert(10, 1001);

        index.remove(10, 9999);
        assert_eq!(index.uuid_for(10), Some(1001));

        index.remove(10, 1001);
        assert_eq!(index.uuid_for(10), None);
        assert!(index.by_uuid.is_empty());

        index.insert(20, 1002);
        index.clear();
        assert_eq!(index.uuid_for(20), None);
        assert!(index.by_uuid.is_empty());
    }

    #[test]
    #[ignore]
    #[allow(clippy::print_stdout)]
    fn bench_300ccu_player_index() {
        use std::hint::black_box;
        use std::time::Instant;

        let mut index = PlayerIndex::default();
        for p in 1i32..=300 {
            index.insert(10_000 + p, p as u128);
        }

        let t_lookup = Instant::now();
        let mut sum = 0u128;
        for i in 0i32..200_000 {
            let entity_id = 10_000 + (i % 350) + 1;
            if let Some(uuid) = index.uuid_for(entity_id) {
                sum = sum.wrapping_add(uuid);
            }
        }
        black_box(sum);
        let lookup_elapsed = t_lookup.elapsed();

        let t_churn = Instant::now();
        for i in 0i32..3_000 {
            let p = (i % 300) + 1;
            let old_eid = 10_000 + p;
            let new_eid = 20_000 + i;
            index.insert(new_eid, p as u128);
            index.remove(old_eid, p as u128);
            index.insert(old_eid, p as u128);
        }
        black_box(index.by_entity_id.len());
        let churn_elapsed = t_churn.elapsed();

        println!(
            "[BENCH] player_index_300ccu: 200k_uuid_for={:?}, 3k_rejoin_churn={:?}",
            lookup_elapsed, churn_elapsed
        );
    }
}
