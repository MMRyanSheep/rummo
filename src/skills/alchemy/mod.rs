pub(crate) mod catalysis;
pub(crate) mod config;
pub(crate) mod recipes;
pub(crate) mod stand_tracker;

use pumpkin_plugin_api::block_entity::{BlockEntityType, ContainerBlockEntity};
use pumpkin_plugin_api::common::BlockPos;
use pumpkin_plugin_api::{ItemStack, Server};

use crate::vanilla_key;

pub(crate) const INGREDIENT_SLOT: u32 = 3;
const FUEL_SLOT: u32 = 4;

pub(crate) fn brewing_stand_container(
    server: &Server,
    world_name: &str,
    pos: BlockPos,
) -> Option<ContainerBlockEntity> {
    let world = server.get_world_by_name(world_name)?;
    match world.get_block_entity(pos)? {
        BlockEntityType::BrewingStandBlockEntity(stand) => Some(stand.get_container()),
        _ => None,
    }
}

pub(crate) async fn ingredient_id(stack: &ItemStack) -> Option<String> {
    let key = stack.get_registry_key().await;
    let id = vanilla_key(&key)?;
    recipes::is_vanilla_ingredient(id).then(|| id.to_owned())
}

pub(crate) async fn can_accept_ingredient(container: &ContainerBlockEntity, item_id: &str) -> bool {
    let Some(existing) = container.get_stack(INGREDIENT_SLOT) else {
        return true;
    };
    let key = existing.get_registry_key().await;
    vanilla_key(&key) == Some(item_id)
        && existing.get_count().await < existing.get_max_count().await
}

pub(crate) async fn fuel_slot_absorbs(container: &ContainerBlockEntity, clicked_count: u8) -> bool {
    let Some(fuel) = container.get_stack(FUEL_SLOT) else {
        return true;
    };
    let key = fuel.get_registry_key().await;
    if vanilla_key(&key) != Some("blaze_powder") {
        return false;
    }
    let count = fuel.get_count().await;
    let max_count = fuel.get_max_count().await;
    u16::from(count) + u16::from(clicked_count) <= u16::from(max_count)
}
