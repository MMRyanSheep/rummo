use std::sync::Arc;

use pumpkin_plugin_api::common::Hand;
use pumpkin_plugin_api::events::{BlockDropItemEvent, EventHandler, EventPriority, EventRef};
use pumpkin_plugin_api::text::TextComponent;
use pumpkin_plugin_api::{Context, ItemStack, Server};

use crate::abilities::ability_manager::AbilityId;
use crate::abilities::active_ability_manager;
use crate::abilities::woodcutting::tree_feller;
use crate::enchantments::auto_smelt;
use crate::i18n;
use crate::keys::RegistryKey;
use crate::skills::axes::is_axe;
use crate::skills::excavation;
use crate::skills::herbalism;
use crate::skills::mining::{
    self,
    drop_multiplier_service::{self, DropMultiplier},
};
use crate::skills::placed_block_tracker;
use crate::skills::skill_manager::{SkillManager, SkillType, player_uuid};
use crate::state::PluginState;

pub(crate) fn register(context: &Context, state: Arc<PluginState>) {
    context.register_event_handler(BlockDropItems { state }, EventPriority::Highest, true);
}

struct BlockDropItems {
    state: Arc<PluginState>,
}

// FIXME(pumpkin-upstream): Upstream Pumpkin's `BlockDropItemEvent` is not fully
// implemented yet, so every feature driven by this handler (survival-mode Tree Feller,
// Mining double/triple ore drops, Herbalism block-break double/triple drops, Green Thumb
// crop auto-replanting, and Excavation Archaeology treasure drops) does not take effect
// in-game until upstream finishes `BlockDropItemEvent`.
impl EventHandler<BlockDropItemEvent> for BlockDropItems {
    async fn handle(&self, server: Server, event: EventRef<'_, BlockDropItemEvent>) {
        let Ok(mut data) = event.get() else {
            return;
        };
        if data.cancelled || data.items.is_empty() {
            return;
        }
        let Some(player) = data.player.as_ref() else {
            return;
        };
        // Drops fire before replacement, so the world still holds the broken block state.
        let state_id = data.target_world.get_block_state_id(data.block_pos);
        // FIXME(pumpkin-upstream): Survival-mode Tree Feller (when `should_drop` is true)
        // relies on `BlockDropItemEvent`, which is unfinished upstream, so it does not
        // take effect in-game yet.
        if let Some(kind) = tree_feller::wood_kind_from_state_id(state_id) {
            if !active_ability_manager::is_active(player_uuid(player), AbilityId::TreeFeller) {
                return;
            }
            let Some(hand) = player.get_item_in_hand(Hand::Right) else {
                return;
            };
            if !is_axe(&hand.get_registry_key().await) {
                return;
            }
            let Some(expected) = RegistryKey::new(kind.item_key()).vanilla() else {
                return;
            };
            let mut drops_origin = false;
            for stack in &data.items {
                let key = stack.get_registry_key().await;
                if is_container_item(&key) {
                    return;
                }
                drops_origin |= RegistryKey::new(&key).vanilla() == Some(expected);
            }
            if drops_origin {
                let drops = tree_feller::fell_tree_verified(
                    &data.target_world,
                    kind,
                    data.block_pos,
                    |drops| {
                        apply_tree_drops(&event, drops);
                    },
                )
                .await;
                drop(data);
                if !drops.is_empty() {
                    apply_tree_drops_async(&event, &drops).await;
                }
            }
            return;
        }
        // FIXME(pumpkin-upstream): Mining double/triple ore drops and Auto-Smelt ore
        // smelting rely on `BlockDropItemEvent`, which is unfinished upstream, so they do
        // not take effect in-game yet.
        if mining::is_tracked_ore_state_id(state_id) {
            for stack in &data.items {
                if is_container_item(&stack.get_registry_key().await) {
                    return;
                }
            }
            let mut modified = false;
            // Only natural ores qualify for Mining double/triple drops: ores a player
            // recently placed are refused, but still qualify for Auto-Smelt below.
            if !placed_block_tracker::take_recent_placement(&data.target_world, data.block_pos) {
                match drop_multiplier_service::roll(player) {
                    Ok(multiplier) if multiplier != DropMultiplier::Normal => {
                        multiply_stacks(&mut data.items, multiplier).await;
                        modified = true;
                    }
                    Ok(_) => {}
                    Err(error) => {
                        tracing::error!(%error, "Failed to calculate mining drop probabilities");
                    }
                }
            }
            if let Some(hand) = player.get_item_in_hand(Hand::Right)
                && auto_smelt::has_auto_smelt(&hand).await
                && smelt_ore_drops(&mut data.items).await
            {
                modified = true;
            }
            if modified && let Err(error) = event.set(data) {
                tracing::error!(%error, "Failed to apply ore block drops");
            }
            return;
        }

        // FIXME(pumpkin-upstream): Excavation Archaeology / Treasure Hunt drops rely on
        // `BlockDropItemEvent`, which is unfinished upstream, so treasures do not drop
        // in-game yet.
        if self
            .state
            .excavation_treasures
            .is_excavation_state_id(state_id)
        {
            if placed_block_tracker::take_recent_placement(&data.target_world, data.block_pos) {
                return;
            }
            for stack in &data.items {
                if is_container_item(&stack.get_registry_key().await) {
                    return;
                }
            }
            let Some(hand) = player.get_item_in_hand(Hand::Right) else {
                return;
            };
            if !excavation::is_shovel(&hand.get_registry_key().await) {
                return;
            }
            let player_id = player_uuid(player);
            let level = match SkillManager::get_level_by_uuid(player_id, SkillType::Excavation) {
                Ok(level) => level,
                Err(error) => {
                    tracing::error!(%error, "Failed to read excavation level for block drops");
                    return;
                }
            };
            let giga_drill_breaker =
                active_ability_manager::is_active(player_id, AbilityId::GigaDrillBreaker);
            let rolled = self.state.excavation_treasures.roll_for_state_id(
                state_id,
                level,
                giga_drill_breaker,
            );
            if rolled.is_empty() {
                return;
            }
            let mut bonus_xp = 0u32;
            for treasure in &rolled {
                data.items
                    .push(ItemStack::new(treasure.item, treasure.amount));
                bonus_xp = bonus_xp.saturating_add(treasure.xp);
            }
            let player_uuid_raw = player.get_id();
            let player_entity_id = player.as_entity().get_id();
            if let Err(error) = event.set(data) {
                tracing::error!(%error, "Failed to apply excavation treasure drops");
                return;
            }
            if let Some(online) = server.get_player_by_uuid(player_uuid_raw)
                && online.as_entity().get_id() == player_entity_id
            {
                if bonus_xp > 0
                    && let Err(error) = SkillManager::add_exp_with_uuid(
                        &online,
                        player_id,
                        SkillType::Excavation,
                        bonus_xp,
                    )
                {
                    tracing::error!(%error, "Failed to add excavation treasure experience");
                }
                let messages = i18n::for_player(&online);
                online.show_actionbar(TextComponent::text(
                    messages.text("excavation.treasure_found"),
                ));
            }
            return;
        }

        let can_multiply_herbalism = herbalism::double_drops::can_multiply_state_id(state_id);
        let replant = herbalism::green_thumb::replant_entry(state_id);
        if !can_multiply_herbalism && replant.is_none() {
            return;
        }
        for stack in &data.items {
            if is_container_item(&stack.get_registry_key().await) {
                return;
            }
        }
        let player_id = player_uuid(player);
        let level = match SkillManager::get_level_by_uuid(player_id, SkillType::Herbalism) {
            Ok(level) => level,
            Err(error) => {
                tracing::error!(%error, "Failed to read herbalism level for block drops");
                return;
            }
        };

        let mut modified = false;
        // FIXME(pumpkin-upstream): Herbalism block-break double drops and Green Terra
        // triple drops rely on `BlockDropItemEvent`, which is unfinished upstream, so
        // they do not take effect when breaking blocks yet.
        if can_multiply_herbalism {
            let green_terra = active_ability_manager::is_active(player_id, AbilityId::GreenTerra);
            let multiplier = herbalism::double_drops::roll_with_level(
                &self.state.herbalism.double_drops,
                level,
                green_terra,
            );
            if multiplier != DropMultiplier::Normal {
                multiply_stacks(&mut data.items, multiplier).await;
                modified = true;
            }
        }

        // FIXME(pumpkin-upstream): Green Thumb crop auto-replanting relies on
        // `BlockDropItemEvent`, which is unfinished upstream, so it does not take effect
        // in-game yet.
        let mut replant_after_drops = None;
        let mut replant_from_inventory = None;
        if let Some(entry) = replant
            && herbalism::green_thumb::roll_crop(&self.state.herbalism.green_thumb, level)
        {
            let seed_item = entry.crop.seed_item();
            if herbalism::green_thumb::consume_seed_from_drops(&mut data.items, seed_item).await {
                modified = true;
                replant_after_drops = Some(entry);
            } else {
                replant_from_inventory = Some(entry);
            }
        }

        let world_id = data.target_world.get_id();
        let block_pos = data.block_pos;
        let player_uuid_raw = player.get_id();
        let player_entity_id = player.as_entity().get_id();

        if modified && let Err(error) = event.set(data) {
            tracing::error!(%error, "Failed to apply herbalism block drops");
            return;
        }

        if let Some(entry) = replant_after_drops {
            herbalism::green_thumb::schedule_replant(world_id, block_pos, entry);
        } else if let Some(entry) = replant_from_inventory
            && let Some(online) = server.get_player_by_uuid(player_uuid_raw)
            && online.as_entity().get_id() == player_entity_id
            && herbalism::green_thumb::consume_seed_from_inventory(&online, entry.crop.seed_item())
                .await
        {
            herbalism::green_thumb::schedule_replant(world_id, block_pos, entry);
        }
    }
}

async fn apply_tree_drops_async(
    event: &EventRef<'_, BlockDropItemEvent>,
    drops: &[(tree_feller::WoodKind, u16)],
) {
    // A failed set consumes the record. Retry only against the same live event.
    let mut last_error = None;
    for _ in 0..2 {
        match event.get() {
            Ok(mut current) => {
                if current.cancelled {
                    return;
                }
                tree_feller::merge_drops(&mut current.items, drops).await;
                match event.set(current) {
                    Ok(()) => return,
                    Err(error) => last_error = Some(error),
                }
            }
            Err(error) => last_error = Some(error),
        }
    }
    if let Some(error) = last_error {
        tracing::error!(%error, "Failed to apply tree feller block drops");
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

pub(crate) async fn smelt_ore_drops(items: &mut [ItemStack]) -> bool {
    let mut smelted = false;
    for stack in items.iter_mut() {
        let key = stack.get_registry_key().await;
        let Some(output_key) = auto_smelt::smelted_ore_drop(&key) else {
            continue;
        };
        let count = stack.get_count().await;
        if count == 0 {
            continue;
        }
        *stack = ItemStack::new(output_key, count);
        smelted = true;
    }
    smelted
}

pub(crate) async fn multiply_stacks(items: &mut Vec<ItemStack>, multiplier: DropMultiplier) {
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
            let mut remaining = total - first;
            while remaining > 0 {
                let count = remaining.min(limit);
                overflow.push(stack.with_count(count as u8).await);
                remaining -= count;
            }
        }
    }
    items.extend(overflow);
}

pub(crate) fn is_container_item<'a>(key: impl Into<RegistryKey<'a>>) -> bool {
    matches!(
        key.into().vanilla(),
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
