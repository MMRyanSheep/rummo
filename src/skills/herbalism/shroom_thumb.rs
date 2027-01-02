use pumpkin_plugin_api::common::{BlockPos, GameMode, Hand};
use pumpkin_plugin_api::inventory::{SlotEditBatch, TransactionError};
use pumpkin_plugin_api::text::TextComponent;
use pumpkin_plugin_api::wit::pumpkin::plugin::sounds::SoundCategory;
use pumpkin_plugin_api::world::BlockFlags;
use pumpkin_plugin_api::{Player, Server};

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

const MAX_PAIR_ATTEMPTS: usize = 2;

/// Returns `(held_id, complementary_id)` if `item_key` is a red or brown mushroom.
fn mushroom_pair(
    item_key: &str,
) -> Option<(super::VanillaItemId<'static>, super::VanillaItemId<'static>)> {
    match vanilla_key(item_key)? {
        "red_mushroom" => Some((
            super::VanillaItemId::parse("red_mushroom")?,
            super::VanillaItemId::parse("brown_mushroom")?,
        )),
        "brown_mushroom" => Some((
            super::VanillaItemId::parse("brown_mushroom")?,
            super::VanillaItemId::parse("red_mushroom")?,
        )),
        _ => None,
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
    let Some((held_id, other_id)) = mushroom_pair(&held_stack.get_registry_key().await) else {
        return false;
    };
    if !same_online_session(server, player) {
        return false;
    }

    if gamemode != GameMode::Creative
        && !consume_mushroom_pair(player, hand, held_id, other_id).await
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
    held_id: super::VanillaItemId<'_>,
    other_id: super::VanillaItemId<'_>,
) -> bool {
    let inventory = player.get_inventory();
    match hand {
        Hand::Right => {
            let storage = inventory.as_inventory();
            // Fast path: when both mushrooms live in the 36-slot main storage (0..36),
            // consume both slots in a single atomic `apply_checked` transaction.
            let mut found_in_storage = false;
            for _ in 0..MAX_PAIR_ATTEMPTS {
                let held_slot = u32::from(inventory.get_selected_slot());
                let Some((other_slot, other_stack, other_count)) =
                    super::find_matching_storage_slot(&storage, other_id, Some(held_slot)).await
                else {
                    found_in_storage = false;
                    break;
                };
                found_in_storage = true;
                let Some((held_stack, held_count)) =
                    super::read_matching_slot(&storage, held_slot, held_id).await
                else {
                    return false;
                };
                let held_replacement = super::decrement_replacement(&held_stack, held_count).await;
                let other_replacement =
                    super::decrement_replacement(&other_stack, other_count).await;
                match SlotEditBatch::new()
                    .replace(held_slot, Some(held_stack), held_replacement)
                    .replace(other_slot, Some(other_stack), other_replacement)
                    .commit(&storage)
                    .await
                {
                    Ok(()) => return true,
                    Err(TransactionError::Mismatch) => continue,
                    Err(_) => return false,
                }
            }
            if found_in_storage {
                return false;
            }

            // Fallback: the complementary mushroom is in the off-hand slot (outside 0..36).
            if !super::has_off_hand_item(&inventory, other_id).await {
                return false;
            }
            let Some(refund_held) = super::consume_checked_with_refund(
                &inventory,
                super::ConsumeSource::MainHand,
                held_id,
            )
            .await
            else {
                return false;
            };
            if !super::consume_off_hand(&inventory, other_id).await {
                inventory.give_item(refund_held, true).await;
                inventory.sync();
                return false;
            }
            true
        }
        Hand::Left => {
            if !super::has_off_hand_item(&inventory, held_id).await {
                return false;
            }
            let Some(refund_other) = super::consume_checked_with_refund(
                &inventory,
                super::ConsumeSource::Storage,
                other_id,
            )
            .await
            else {
                return false;
            };
            if !super::consume_off_hand(&inventory, held_id).await {
                inventory.give_item(refund_other, true).await;
                inventory.sync();
                return false;
            }
            true
        }
    }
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
            mushroom_pair("minecraft:red_mushroom").map(|(a, b)| (a.as_str(), b.as_str())),
            Some(("red_mushroom", "brown_mushroom"))
        );
        assert_eq!(
            mushroom_pair("brown_mushroom").map(|(a, b)| (a.as_str(), b.as_str())),
            Some(("brown_mushroom", "red_mushroom"))
        );
        assert_eq!(mushroom_pair("minecraft:crimson_fungus"), None);
        assert_eq!(mushroom_pair("custom:red_mushroom"), None);
    }
}
