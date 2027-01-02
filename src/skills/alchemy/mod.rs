pub(crate) mod catalysis;
pub(crate) mod config;
pub(crate) mod recipes;

use pumpkin_plugin_api::block_entity::{BlockEntityType, ContainerBlockEntity};
use pumpkin_plugin_api::common::BlockPos;
use pumpkin_plugin_api::{ItemStack, Server};

use crate::keys::RegistryKey;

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

pub(crate) async fn ingredient_id(stack: &ItemStack) -> Option<&'static str> {
    let key = stack.get_registry_key().await;
    recipes::canonical_vanilla_ingredient(&key)
}

pub(crate) async fn can_accept_ingredient<'a>(
    container: &ContainerBlockEntity,
    item_id: impl Into<RegistryKey<'a>>,
) -> bool {
    let Some(expected) = item_id.into().vanilla() else {
        return false;
    };
    let Some(existing) = container.get_stack(INGREDIENT_SLOT) else {
        return true;
    };
    let key = existing.get_registry_key().await;
    RegistryKey::new(&key).vanilla() == Some(expected)
        && existing.get_count().await < existing.get_max_count().await
}

pub(crate) async fn fuel_slot_absorbs(container: &ContainerBlockEntity, clicked_count: u8) -> bool {
    let Some(fuel) = container.get_stack(FUEL_SLOT) else {
        return true;
    };
    let key = fuel.get_registry_key().await;
    if RegistryKey::new(&key).vanilla() != Some("blaze_powder") {
        return false;
    }
    let count = fuel.get_count().await;
    let max_count = fuel.get_max_count().await;
    u16::from(count) + u16::from(clicked_count) <= u16::from(max_count)
}
