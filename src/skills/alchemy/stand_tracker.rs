use std::sync::Arc;

use pumpkin_plugin_api::common::BlockPos;
use pumpkin_plugin_api::{Player, World};

use crate::skills::block_owner_tracker::BlockOwnerTracker;

static STAND_TRACKER: BlockOwnerTracker =
    BlockOwnerTracker::new("brewing stand tracker lock", "brewing stand cleanup lock");

#[inline]
pub(crate) fn has_open_stands() -> bool {
    STAND_TRACKER.has_open()
}

#[inline]
pub(crate) fn has_owners() -> bool {
    STAND_TRACKER.has_owners()
}

pub(crate) fn record_open(player: &Player, world: &World, pos: BlockPos) {
    STAND_TRACKER.record_open(player, world, pos);
}

pub(crate) fn clear_open(player: &Player) {
    STAND_TRACKER.clear_open(player);
}

pub(crate) fn clear_open_uuid(uuid: u128) {
    STAND_TRACKER.clear_open_uuid(uuid);
}

pub(crate) fn get_open_stand_uuid(uuid: u128) -> Option<(Arc<str>, BlockPos)> {
    STAND_TRACKER.get_open_uuid(uuid)
}

/// Records `uuid` as the owner of `(world, pos)` if they still have that stand open.
pub(crate) fn record_owner_if_open_uuid(uuid: u128, world: &str, pos: BlockPos) {
    STAND_TRACKER.record_owner_if_open_uuid(uuid, world, pos);
}

pub(crate) fn touch_owner(world: &str, pos: BlockPos) {
    STAND_TRACKER.touch_owner(world, pos);
}

pub(crate) fn clear_owner(world: &str, pos: BlockPos) {
    STAND_TRACKER.clear_owner(world, pos);
}

/// Returns the non-expired owner UUID for the brewing stand at `(world, pos)`.
pub(crate) fn owner_at(world: &World, pos: BlockPos) -> Option<u128> {
    STAND_TRACKER.owner_at(world, pos)
}

/// Returns all non-expired `(world_name, owner_uuid)` candidates for `pos`.
pub(crate) fn candidates_at(pos: BlockPos) -> Vec<(Arc<str>, u128)> {
    STAND_TRACKER.candidates_at(pos)
}

pub(crate) fn schedule_cleanup() {
    STAND_TRACKER.start_cleanup();
}

pub(crate) fn clear() {
    STAND_TRACKER.clear();
}
