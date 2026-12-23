use pumpkin_plugin_api::common::{BlockPos, GameMode, Hand};
use pumpkin_plugin_api::text::TextComponent;
use pumpkin_plugin_api::wit::pumpkin::plugin::sounds::SoundCategory;
use pumpkin_plugin_api::world::BlockFlags;
use pumpkin_plugin_api::{ItemStack, Player, Server};

use super::config::ShroomThumbConfig;
use crate::i18n;
use crate::skills::skill_manager::{SkillManager, SkillType, player_uuid};
use crate::vanilla_key;

const MYCELIUM_BLOCK: &str = "minecraft:mycelium";
const PLACE_SOUND: &str = "minecraft:block.grass.place";
const SOUND_VOLUME: f32 = 1.0;
const SOUND_PITCH: f32 = 1.0;

/// Reports whether `block` can be turned into Mycelium by Shroom Thumb.
pub(crate) fn is_convertible_block(block: &str) -> bool {
    matches!(
        vanilla_key(block),
        Some("dirt" | "grass_block" | "coarse_dirt" | "rooted_dirt")
    )
}

/// Linear Shroom Thumb chance in `[0.0, 1.0]` once `level >= unlock_level`.
pub(crate) fn chance(config: &ShroomThumbConfig, level: u32) -> f64 {
    if level < config.unlock_level || config.max_level == 0 {
        return 0.0;
    }
    let ratio = f64::from(level.min(config.max_level)) / f64::from(config.max_level);
    (ratio * config.max_chance).clamp(0.0, 1.0)
}

/// Returns `(held_id, complementary_item_key)` if `item_key` is a red or brown mushroom.
fn mushroom_pair(item_key: &str) -> Option<(&'static str, &'static str)> {
    match vanilla_key(item_key)? {
        "red_mushroom" => Some(("red_mushroom", "minecraft:brown_mushroom")),
        "brown_mushroom" => Some(("brown_mushroom", "minecraft:red_mushroom")),
        _ => None,
    }
}

const fn opposite_hand(hand: Hand) -> Hand {
    match hand {
        Hand::Left => Hand::Right,
        Hand::Right => Hand::Left,
    }
}

/// Handles sneak-right-clicking soil with a mushroom while carrying both red and brown mushrooms.
/// Returns `true` if Shroom Thumb handled the interaction (the caller should cancel block placement).
pub(crate) async fn try_convert_mycelium(
    server: &Server,
    player: &Player,
    hand: Hand,
    pos: BlockPos,
    block: &str,
    config: &ShroomThumbConfig,
) -> bool {
    if !player.as_entity().is_sneaking() || !is_convertible_block(block) {
        return false;
    }
    let gamemode = player.get_gamemode();
    if !matches!(gamemode, GameMode::Survival | GameMode::Creative) {
        return false;
    }
    let player_id = player_uuid(player);
    let level = match SkillManager::get_level_by_uuid(player_id, SkillType::Herbalism) {
        Ok(level) => level,
        Err(error) => {
            tracing::error!(%error, "Failed to read herbalism level for Shroom Thumb");
            return false;
        }
    };
    let success_chance = chance(config, level);
    if success_chance <= 0.0 {
        return false;
    }

    let Some(held_stack) = player.get_item_in_hand(hand) else {
        return false;
    };
    let Some((held_id, other_key)) = mushroom_pair(&held_stack.get_registry_key().await) else {
        return false;
    };
    if !same_online_session(server, player) {
        return false;
    }

    if gamemode != GameMode::Creative
        && !consume_mushroom_pair(player, hand, held_id, other_key).await
    {
        return false;
    }
    if !same_online_session(server, player) {
        return false;
    }

    let world = player.get_world();
    if !is_convertible_block(&world.get_block(pos).name) {
        return true;
    }

    if fastrand::f64() < success_chance {
        let flags = BlockFlags::NOTIFY_NEIGHBORS | BlockFlags::NOTIFY_LISTENERS;
        if !world
            .set_block_by_name(pos, MYCELIUM_BLOCK.to_owned(), flags)
            .await
        {
            tracing::error!("Failed to convert block into mycelium");
            return true;
        }
        let center = (
            f64::from(pos.x) + 0.5,
            f64::from(pos.y) + 0.5,
            f64::from(pos.z) + 0.5,
        );
        world.play_custom_sound(
            PLACE_SOUND,
            SoundCategory::Blocks,
            center,
            SOUND_VOLUME,
            SOUND_PITCH,
        );
    } else {
        let messages = i18n::for_player(player);
        player.show_actionbar(TextComponent::text(
            messages.text("herbalism.shroom_thumb_failed"),
        ));
    }
    true
}

async fn consume_mushroom_pair(
    player: &Player,
    hand: Hand,
    held_id: &str,
    other_key: &str,
) -> bool {
    let inventory = player.get_inventory();
    let other_hand = opposite_hand(hand);
    let other_id = vanilla_key(other_key).unwrap_or(other_key);

    let has_other_in_storage = inventory.as_inventory().contains_item(other_key);
    let has_other_in_other_hand = if !has_other_in_storage {
        match inventory.get_item_in_hand(other_hand) {
            Some(stack) => vanilla_key(&stack.get_registry_key().await) == Some(other_id),
            None => false,
        }
    } else {
        false
    };
    if !has_other_in_storage && !has_other_in_other_hand {
        return false;
    }

    // Consume the complementary mushroom first, then the held one (refunding on concurrent loss).
    let consumed_other = if inventory
        .as_inventory()
        .remove_by_id(other_key.to_owned(), 1)
        .await
        == 0
    {
        true
    } else {
        consume_from_hand(player, other_hand, other_id).await
    };
    if !consumed_other {
        return false;
    }

    if !consume_from_hand(player, hand, held_id).await {
        inventory
            .give_item(ItemStack::new(other_key, 1), true)
            .await;
        inventory.sync();
        return false;
    }

    inventory.sync();
    true
}

async fn consume_from_hand(player: &Player, hand: Hand, expected_id: &str) -> bool {
    let inventory = player.get_inventory();
    let Some(stack) = inventory.get_item_in_hand(hand) else {
        return false;
    };
    if vanilla_key(&stack.get_registry_key().await) != Some(expected_id) {
        return false;
    }
    let count = stack.get_count().await;
    if count == 0 {
        return false;
    }
    if count > 1 {
        stack.set_count(count - 1).await;
        inventory.set_item_in_hand(hand, Some(stack)).await;
    } else {
        inventory.set_item_in_hand(hand, None).await;
    }
    true
}

fn same_online_session(server: &Server, player: &Player) -> bool {
    server
        .get_player_by_uuid(player.get_id())
        .is_some_and(|online| online.as_entity().get_id() == player.as_entity().get_id())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enforces_unlock_level_and_scales_to_half_chance() {
        let config = ShroomThumbConfig::default();
        assert_eq!(chance(&config, 0), 0.0);
        assert_eq!(chance(&config, 14), 0.0);
        assert!((chance(&config, 15) - 0.075).abs() < 1e-12);
        assert!((chance(&config, 50) - 0.25).abs() < 1e-12);
        assert!((chance(&config, 100) - 0.50).abs() < 1e-12);
        assert!((chance(&config, 150) - 0.50).abs() < 1e-12);
    }

    #[test]
    fn recognizes_convertible_soil_blocks_and_mushroom_pairs() {
        for block in [
            "dirt",
            "minecraft:dirt",
            "minecraft:grass_block",
            "minecraft:coarse_dirt",
            "minecraft:rooted_dirt",
        ] {
            assert!(is_convertible_block(block), "{block}");
        }
        for block in [
            "minecraft:mycelium",
            "minecraft:podzol",
            "minecraft:farmland",
            "custom:dirt",
        ] {
            assert!(!is_convertible_block(block), "{block}");
        }

        assert_eq!(
            mushroom_pair("minecraft:red_mushroom"),
            Some(("red_mushroom", "minecraft:brown_mushroom"))
        );
        assert_eq!(
            mushroom_pair("brown_mushroom"),
            Some(("brown_mushroom", "minecraft:red_mushroom"))
        );
        assert_eq!(mushroom_pair("minecraft:crimson_fungus"), None);
        assert_eq!(mushroom_pair("custom:red_mushroom"), None);
    }
}
