use pumpkin_plugin_api::events::{BlockDropItemEvent, EventData, EventHandler, EventPriority};
use pumpkin_plugin_api::{Context, Item, ItemStack, ItemStackExt, Result, Server};

use crate::abilities::woodcutting::tree_feller;
use crate::skills::mining::drop_multiplier_service::{self, DropMultiplier};
use crate::skills::mining::placed_ore_tracker;

// Pumpkin 0.2.2 needs patches/pumpkin-block-drop-item.patch to pass the player and apply item edits.
pub(crate) fn register(context: &Context) -> Result<()> {
    context.register_event_handler(BlockDropItems, EventPriority::Highest, true)?;
    Ok(())
}

struct BlockDropItems;

impl EventHandler<BlockDropItemEvent> for BlockDropItems {
    fn handle(
        &self,
        _server: Server,
        mut data: EventData<BlockDropItemEvent>,
    ) -> EventData<BlockDropItemEvent> {
        let pending_tree_drops =
            tree_feller::take_pending_drops(&data.target_world, data.block_pos);
        if data.cancelled {
            return data;
        }
        if let Some(drops) = pending_tree_drops {
            tree_feller::append_drops(&mut data.items, &drops);
            return data;
        }
        if data.items.is_empty()
            || data
                .items
                .iter()
                .any(|stack| stack.get_item().is_some_and(is_container_item))
        {
            return data;
        }
        // Only drops from a block that a player broke can be multiplied.
        let Some(player) = data.player.as_ref() else {
            return data;
        };
        // Drops fire before the block is replaced, so the world still holds the broken block.
        // Only natural ores qualify: ores a player recently placed are refused.
        let block = data.target_world.get_block(data.block_pos);
        if !placed_ore_tracker::can_multiply_drops(player, &block.name, data.block_pos) {
            return data;
        }
        let multiplier = match drop_multiplier_service::roll(player) {
            Ok(multiplier) => multiplier,
            Err(error) => {
                tracing::error!(%error, "Failed to calculate mining drop probabilities");
                return data;
            }
        };
        if multiplier != DropMultiplier::Normal {
            multiply_stacks(&mut data.items, multiplier);
        }
        data
    }
}

fn multiply_stacks(items: &mut Vec<ItemStack>, multiplier: DropMultiplier) {
    let mut overflow = Vec::new();
    for stack in items.iter() {
        let total = u16::from(stack.get_count()) * multiplier as u16;
        if total == 0 {
            continue;
        }

        let limit = u16::from(stack.get_max_count().max(1));
        let first = total.min(limit);
        stack.set_count(first as u8);
        if total > first {
            let registry_key = stack.get_registry_key();
            let components = stack.get_components();
            let mut remaining = total - first;
            while remaining > 0 {
                let count = remaining.min(limit);
                let extra = ItemStack::new(&registry_key, count as u8);
                for component in &components {
                    extra.set_component(component.component, &component.value);
                }
                overflow.push(extra);
                remaining -= count;
            }
        }
    }
    items.extend(overflow);
}

fn is_container_item(item: Item) -> bool {
    matches!(
        item,
        Item::Chest
            | Item::TrappedChest
            | Item::EnderChest
            | Item::CopperChest
            | Item::ExposedCopperChest
            | Item::WeatheredCopperChest
            | Item::OxidizedCopperChest
            | Item::WaxedCopperChest
            | Item::WaxedExposedCopperChest
            | Item::WaxedWeatheredCopperChest
            | Item::WaxedOxidizedCopperChest
            | Item::Barrel
            | Item::ShulkerBox
            | Item::WhiteShulkerBox
            | Item::OrangeShulkerBox
            | Item::MagentaShulkerBox
            | Item::LightBlueShulkerBox
            | Item::YellowShulkerBox
            | Item::LimeShulkerBox
            | Item::PinkShulkerBox
            | Item::GrayShulkerBox
            | Item::LightGrayShulkerBox
            | Item::CyanShulkerBox
            | Item::PurpleShulkerBox
            | Item::BlueShulkerBox
            | Item::BrownShulkerBox
            | Item::GreenShulkerBox
            | Item::RedShulkerBox
            | Item::BlackShulkerBox
            | Item::Furnace
            | Item::BlastFurnace
            | Item::Smoker
            | Item::Hopper
            | Item::Dispenser
            | Item::Dropper
            | Item::BrewingStand
            | Item::Crafter
            | Item::ChiseledBookshelf
            | Item::DecoratedPot
            | Item::Jukebox
            | Item::Lectern
            | Item::Campfire
            | Item::SoulCampfire
            | Item::Beehive
            | Item::BeeNest
            | Item::OakShelf
            | Item::SpruceShelf
            | Item::BirchShelf
            | Item::JungleShelf
            | Item::AcaciaShelf
            | Item::DarkOakShelf
            | Item::MangroveShelf
            | Item::CherryShelf
            | Item::PaleOakShelf
            | Item::BambooShelf
            | Item::CrimsonShelf
            | Item::WarpedShelf
            | Item::PoplarShelf
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_container_items_and_ignores_regular_drops() {
        for item in [
            Item::Chest,
            Item::TrappedChest,
            Item::EnderChest,
            Item::CopperChest,
            Item::WaxedOxidizedCopperChest,
            Item::Barrel,
            Item::ShulkerBox,
            Item::BlackShulkerBox,
            Item::Furnace,
            Item::BlastFurnace,
            Item::Smoker,
            Item::Hopper,
            Item::Dispenser,
            Item::Dropper,
            Item::BrewingStand,
            Item::Crafter,
            Item::ChiseledBookshelf,
            Item::DecoratedPot,
            Item::Jukebox,
            Item::Lectern,
            Item::Campfire,
            Item::SoulCampfire,
            Item::Beehive,
            Item::BeeNest,
            Item::OakShelf,
            Item::WarpedShelf,
        ] {
            assert!(is_container_item(item));
        }

        for item in [
            Item::Diamond,
            Item::Cobblestone,
            Item::Bookshelf,
            Item::OakPlanks,
            Item::Obsidian,
        ] {
            assert!(!is_container_item(item));
        }
    }
}
