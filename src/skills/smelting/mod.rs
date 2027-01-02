pub(crate) mod config;
pub(crate) mod fuel_efficiency;
pub(crate) mod second_smelt;

use pumpkin_plugin_api::block_entity::{
    BlastingFurnaceBlockEntity, BlockEntityType, ContainerBlockEntity, FurnaceBlockEntity,
    SmokerBlockEntity,
};
use pumpkin_plugin_api::common::BlockPos;
use pumpkin_plugin_api::{ItemStack, Screen, Server, World};

use crate::keys::RegistryKey;

pub(crate) const INPUT_SLOT: u32 = 0;
pub(crate) const FUEL_SLOT: u32 = 1;
pub(crate) const OUTPUT_SLOT: u32 = 2;
pub(crate) const PLAYER_INVENTORY_START_SLOT: i16 = 3;

pub(crate) enum FurnaceEntity {
    Furnace(FurnaceBlockEntity),
    BlastFurnace(BlastingFurnaceBlockEntity),
    Smoker(SmokerBlockEntity),
}

impl FurnaceEntity {
    pub(crate) fn from_world(world: &World, pos: BlockPos) -> Option<Self> {
        match world.get_block_entity(pos)? {
            BlockEntityType::FurnaceBlockEntity(entity) => Some(Self::Furnace(entity)),
            BlockEntityType::BlastingFurnaceBlockEntity(entity) => Some(Self::BlastFurnace(entity)),
            BlockEntityType::SmokerBlockEntity(entity) => Some(Self::Smoker(entity)),
            _ => None,
        }
    }

    pub(crate) fn get_container(&self) -> ContainerBlockEntity {
        match self {
            Self::Furnace(entity) => entity.get_container(),
            Self::BlastFurnace(entity) => entity.get_container(),
            Self::Smoker(entity) => entity.get_container(),
        }
    }

    pub(crate) fn is_burning(&self) -> bool {
        match self {
            Self::Furnace(entity) => entity.is_burning(),
            Self::BlastFurnace(entity) => entity.is_burning(),
            Self::Smoker(entity) => entity.is_burning(),
        }
    }

    pub(crate) fn get_cooking_time_spent(&self) -> u16 {
        match self {
            Self::Furnace(entity) => entity.get_cooking_time_spent(),
            Self::BlastFurnace(entity) => entity.get_cooking_time_spent(),
            Self::Smoker(entity) => entity.get_cooking_time_spent(),
        }
    }
}

pub(crate) const fn is_furnace_screen(window_type: Option<Screen>) -> bool {
    matches!(
        window_type,
        Some(Screen::Furnace | Screen::BlastFurnace | Screen::Smoker)
    )
}

pub(crate) fn is_furnace_block_id<'a>(id: impl Into<RegistryKey<'a>>) -> bool {
    matches!(
        id.into().vanilla(),
        Some("furnace" | "blast_furnace" | "smoker")
    )
}

pub(crate) fn furnace_container(
    server: &Server,
    world_name: &str,
    pos: BlockPos,
) -> Option<ContainerBlockEntity> {
    let world = server.get_world_by_name(world_name)?;
    Some(FurnaceEntity::from_world(&world, pos)?.get_container())
}

pub(crate) async fn is_non_air(stack: &ItemStack) -> bool {
    let key = stack.get_registry_key().await;
    !RegistryKey::new(&key).is_air() && stack.get_count().await > 0
}

pub(crate) async fn can_accept_in_slot<'a>(
    container: &ContainerBlockEntity,
    slot: u32,
    item_key: impl Into<RegistryKey<'a>>,
) -> bool {
    let Some(existing) = container.get_stack(slot) else {
        return true;
    };
    let existing_key = existing.get_registry_key().await;
    let existing_key = RegistryKey::new(&existing_key);
    if existing_key.is_air() {
        return true;
    }
    let count = existing.get_count().await;
    if count == 0 {
        return true;
    }
    existing_key == item_key.into() && count < existing.get_max_count().await
}

pub(crate) async fn can_accept_input_or_fuel<'a>(
    container: &ContainerBlockEntity,
    item_key: impl Into<RegistryKey<'a>>,
) -> bool {
    let item_key = item_key.into();
    can_accept_in_slot(container, INPUT_SLOT, item_key).await
        || can_accept_in_slot(container, FUEL_SLOT, item_key).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_all_cooking_screens_and_blocks() {
        for screen in [Screen::Furnace, Screen::BlastFurnace, Screen::Smoker] {
            assert!(is_furnace_screen(Some(screen)));
        }
        assert!(!is_furnace_screen(Some(Screen::BrewingStand)));
        assert!(!is_furnace_screen(Some(Screen::Generic9x3)));
        assert!(!is_furnace_screen(None));

        for id in [
            "furnace",
            "minecraft:furnace",
            "blast_furnace",
            "minecraft:blast_furnace",
            "smoker",
            "minecraft:smoker",
        ] {
            assert!(is_furnace_block_id(id), "{id}");
        }
        assert!(!is_furnace_block_id("brewing_stand"));
        assert!(!is_furnace_block_id("campfire"));
        assert!(!is_furnace_block_id("custom:furnace"));
    }

    #[test]
    #[ignore]
    #[allow(clippy::print_stdout)]
    fn bench_300ccu_smelting_skills() {
        use std::hint::black_box;
        use std::time::Instant;

        use crate::skills::skill_manager::derived_child_level;

        let config = config::SmeltingConfig::default();
        let burn_times = [200u32, 300, 1600, 2400, 16_000, 20_000];

        let start = Instant::now();
        let mut acc = 0u64;
        for i in 0u32..100_000 {
            let mining_lv = (i % 100) + 1;
            let forging_lv = ((i * 7) % 100) + 1;
            let smelting_lv = derived_child_level(&[mining_lv, forging_lv]);
            let burn = fuel_efficiency::adjusted_burn_time(
                &config.fuel_efficiency,
                smelting_lv,
                burn_times[(i as usize) % burn_times.len()],
            );
            let bonus = u32::from(second_smelt::roll(&config.second_smelt, smelting_lv));
            acc = acc.wrapping_add(u64::from(burn) + u64::from(bonus));
        }
        black_box(acc);
        println!(
            "[BENCH] smelting_skills_300ccu_100k_eval: {:?}",
            start.elapsed()
        );
    }
}
