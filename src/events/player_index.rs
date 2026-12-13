use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use pumpkin_plugin_api::{Context, Player, Server};

use crate::skills::skill_manager::{player_uuid, to_pumpkin_uuid};

static PLAYERS: LazyLock<Mutex<PlayerIndex>> = LazyLock::new(|| Mutex::new(PlayerIndex::default()));

#[derive(Default)]
struct PlayerIndex {
    by_entity_id: HashMap<i32, u128>,
    by_uuid: HashMap<u128, i32>,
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
        if let Some(tracked_entity_id) = self.by_uuid.remove(&uuid)
            && self.by_entity_id.get(&tracked_entity_id) == Some(&uuid)
        {
            self.by_entity_id.remove(&tracked_entity_id);
        }
        if self.by_entity_id.get(&entity_id) == Some(&uuid) {
            self.by_entity_id.remove(&entity_id);
        }
    }

    fn remove_if_matches(&mut self, entity_id: i32, uuid: u128) {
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

    fn clear(&mut self) {
        self.by_entity_id.clear();
        self.by_uuid.clear();
    }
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
}

pub(crate) fn track(player: &Player) {
    let entity_id = player.as_entity().get_id() as i32;
    let uuid = player_uuid(player);
    PLAYERS
        .lock()
        .expect("player index lock")
        .insert(entity_id, uuid);
}

pub(crate) fn untrack(player: &Player) {
    let entity_id = player.as_entity().get_id() as i32;
    let uuid = player_uuid(player);
    PLAYERS
        .lock()
        .expect("player index lock")
        .remove(entity_id, uuid);
}

pub(crate) fn clear() {
    PLAYERS.lock().expect("player index lock").clear();
}

/// Resolves an online player from an entity ID without scanning every online player.
pub(crate) fn get_player(server: &Server, entity_id: i32) -> Option<Player> {
    let uuid = PLAYERS
        .lock()
        .expect("player index lock")
        .uuid_for(entity_id)?;
    let player = server.get_player_by_uuid(to_pumpkin_uuid(uuid));
    if player.is_none() {
        PLAYERS
            .lock()
            .expect("player index lock")
            .remove_if_matches(entity_id, uuid);
    }
    player
}

#[cfg(test)]
mod tests {
    use super::PlayerIndex;

    #[test]
    fn tracks_and_removes_players_by_entity_id() {
        let mut index = PlayerIndex::default();
        index.insert(10, 1001);
        index.insert(20, 1002);

        assert_eq!(index.uuid_for(10), Some(1001));
        assert_eq!(index.uuid_for(20), Some(1002));
        assert_eq!(index.uuid_for(99), None);

        index.remove(10, 1001);
        assert_eq!(index.uuid_for(10), None);
        assert_eq!(index.uuid_for(20), Some(1002));
    }

    #[test]
    fn replaces_stale_mappings_on_rejoin_or_entity_id_reuse() {
        let mut index = PlayerIndex::default();
        index.insert(10, 1001);
        // Same player rejoins with a new entity ID without a prior leave.
        index.insert(11, 1001);
        assert_eq!(index.uuid_for(10), None);
        assert_eq!(index.uuid_for(11), Some(1001));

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

        index.remove_if_matches(10, 9999);
        assert_eq!(index.uuid_for(10), Some(1001));

        index.remove_if_matches(10, 1001);
        assert_eq!(index.uuid_for(10), None);
        assert!(index.by_uuid.is_empty());

        index.insert(20, 1002);
        index.clear();
        assert_eq!(index.uuid_for(20), None);
        assert!(index.by_uuid.is_empty());
    }
}
