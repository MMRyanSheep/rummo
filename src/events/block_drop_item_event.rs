use pumpkin_plugin_api::events::{BlockDropItemEvent, EventHandler, EventPriority, EventRef};
use pumpkin_plugin_api::{Context, ItemStack, Server};

use crate::abilities::woodcutting::tree_feller;
use crate::skills::mining::drop_multiplier_service::{self, DropMultiplier};
use crate::skills::mining::placed_ore_tracker;
use crate::vanilla_key;

pub(crate) fn register(context: &Context) {
    context.register_event_handler(BlockDropItems, EventPriority::Highest, true);
}

struct BlockDropItems;

impl EventHandler<BlockDropItemEvent> for BlockDropItems {
    async fn handle(&self, _server: Server, event: EventRef<'_, BlockDropItemEvent>) {
        let Ok(mut data) = event.get() else {
            return;
        };
        if data.cancelled || data.items.is_empty() {
            return;
        }
        let Some(player) = data.player.as_ref() else {
            return;
        };
        // Drops fire before replacement. Check the loot too in case the position was reused.
        let block = data.target_world.get_block(data.block_pos);
        let id = placed_ore_tracker::block_id(&block.name);
        let mut drops_origin = false;
        for stack in &data.items {
            let key = stack.get_registry_key().await;
            if is_container_item(&key) {
                return;
            }
            drops_origin |= vanilla_key(&key) == Some(id);
        }
        if drops_origin && let Some(kind) = tree_feller::wood_kind_from_block_id(id) {
            tree_feller::try_fell_tree(player, &data.target_world, kind, data.block_pos, |drops| {
                apply_tree_drops(&event, drops);
            })
            .await;
            return;
        }
        // Only natural ores qualify: ores a player recently placed are refused.
        if !placed_ore_tracker::can_multiply_drops(player, &block.name, data.block_pos) {
            return;
        }
        let multiplier = match drop_multiplier_service::roll(player) {
            Ok(multiplier) => multiplier,
            Err(error) => {
                tracing::error!(%error, "Failed to calculate mining drop probabilities");
                return;
            }
        };
        if multiplier != DropMultiplier::Normal {
            multiply_stacks(&mut data.items, multiplier).await;
            if let Err(error) = event.set(data) {
                tracing::error!(%error, "Failed to apply multiplied block drops");
            }
        }
    }
}

fn apply_tree_drops(
    event: &EventRef<'_, BlockDropItemEvent>,
    drops: &[(tree_feller::WoodKind, u16)],
) {
    // A failed set consumes the record. Retry only against the same live event.
    let apply = || {
        let mut current = event.get()?;
        if current.cancelled {
            return Ok(());
        }
        tree_feller::append_drops(&mut current.items, drops);
        event.set(current)
    };
    if let Err(error) = apply().or_else(|_| apply()) {
        tracing::error!(%error, "Failed to apply tree feller block drops");
    }
}

async fn multiply_stacks(items: &mut Vec<ItemStack>, multiplier: DropMultiplier) {
    let mut overflow = Vec::new();
    for stack in items.iter() {
        let total = u16::from(stack.get_count().await) * multiplier as u16;
        if total == 0 {
            continue;
        }

        let limit = u16::from(stack.get_max_count().await.max(1));
        let first = total.min(limit);
        stack.set_count(first as u8).await;
        if total > first {
            let registry_key = stack.get_registry_key().await;
            let components = stack.get_components().await;
            let mut remaining = total - first;
            while remaining > 0 {
                let count = remaining.min(limit);
                let extra = ItemStack::new(&registry_key, count as u8);
                for component in &components {
                    extra
                        .set_component(component.component, component.value.clone())
                        .await;
                }
                overflow.push(extra);
                remaining -= count;
            }
        }
    }
    items.extend(overflow);
}

fn is_container_item(key: &str) -> bool {
    matches!(
        vanilla_key(key),
        Some(
            "chest"
                | "trapped_chest"
                | "ender_chest"
                | "copper_chest"
                | "exposed_copper_chest"
                | "weathered_copper_chest"
                | "oxidized_copper_chest"
                | "waxed_copper_chest"
                | "waxed_exposed_copper_chest"
                | "waxed_weathered_copper_chest"
                | "waxed_oxidized_copper_chest"
                | "barrel"
                | "shulker_box"
                | "white_shulker_box"
                | "orange_shulker_box"
                | "magenta_shulker_box"
                | "light_blue_shulker_box"
                | "yellow_shulker_box"
                | "lime_shulker_box"
                | "pink_shulker_box"
                | "gray_shulker_box"
                | "light_gray_shulker_box"
                | "cyan_shulker_box"
                | "purple_shulker_box"
                | "blue_shulker_box"
                | "brown_shulker_box"
                | "green_shulker_box"
                | "red_shulker_box"
                | "black_shulker_box"
                | "furnace"
                | "blast_furnace"
                | "smoker"
                | "hopper"
                | "dispenser"
                | "dropper"
                | "brewing_stand"
                | "crafter"
                | "chiseled_bookshelf"
                | "decorated_pot"
                | "jukebox"
                | "lectern"
                | "campfire"
                | "soul_campfire"
                | "beehive"
                | "bee_nest"
                | "oak_shelf"
                | "spruce_shelf"
                | "birch_shelf"
                | "jungle_shelf"
                | "acacia_shelf"
                | "dark_oak_shelf"
                | "mangrove_shelf"
                | "cherry_shelf"
                | "pale_oak_shelf"
                | "bamboo_shelf"
                | "crimson_shelf"
                | "warped_shelf"
                | "poplar_shelf"
        )
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_container_items_and_ignores_regular_drops() {
        for key in [
            "minecraft:chest",
            "minecraft:trapped_chest",
            "minecraft:ender_chest",
            "minecraft:copper_chest",
            "minecraft:waxed_oxidized_copper_chest",
            "minecraft:barrel",
            "minecraft:shulker_box",
            "minecraft:black_shulker_box",
            "minecraft:furnace",
            "minecraft:blast_furnace",
            "minecraft:smoker",
            "minecraft:hopper",
            "minecraft:dispenser",
            "minecraft:dropper",
            "minecraft:brewing_stand",
            "minecraft:crafter",
            "minecraft:chiseled_bookshelf",
            "minecraft:decorated_pot",
            "minecraft:jukebox",
            "minecraft:lectern",
            "minecraft:campfire",
            "minecraft:soul_campfire",
            "minecraft:beehive",
            "minecraft:bee_nest",
            "minecraft:oak_shelf",
            "minecraft:warped_shelf",
        ] {
            assert!(is_container_item(key), "{key}");
        }

        for key in [
            "minecraft:diamond",
            "minecraft:cobblestone",
            "minecraft:bookshelf",
            "minecraft:oak_planks",
            "minecraft:obsidian",
            "custom:chest",
        ] {
            assert!(!is_container_item(key), "{key}");
        }
    }
}
