use std::future::{Future, poll_fn};
use std::pin::Pin;
use std::task::Poll;

use pumpkin_plugin_api::wit::pumpkin::plugin::data_components::DataComponent;
use pumpkin_plugin_api::{ItemStack, Player, PlayerInventory};

const DAMAGE_PER_LEVEL: f32 = 3.0;
const MAX_LEVEL: u32 = 100;
const MAX_CRIT_CHANCE: f64 = 0.325;

#[derive(Clone, Copy)]
enum ArmorSlot {
    Boots,
    Leggings,
    Chestplate,
    Helmet,
}

impl ArmorSlot {
    fn get(self, inventory: &PlayerInventory) -> Option<ItemStack> {
        match self {
            Self::Boots => inventory.get_boots(),
            Self::Leggings => inventory.get_leggings(),
            Self::Chestplate => inventory.get_chestplate(),
            Self::Helmet => inventory.get_helmet(),
        }
    }

    async fn set(self, inventory: &PlayerInventory, item: Option<ItemStack>) {
        match self {
            Self::Boots => inventory.set_boots(item).await,
            Self::Leggings => inventory.set_leggings(item).await,
            Self::Chestplate => inventory.set_chestplate(item).await,
            Self::Helmet => inventory.set_helmet(item).await,
        }
    }
}

pub(crate) async fn wear_player_armor(player: &Player, level: u32) {
    if !is_crit(level) {
        return;
    }
    let durability_loss = durability_loss_for_level(level);
    if durability_loss == 0 {
        return;
    }

    let inventory = player.get_inventory();
    // WIT order: [boots, leggings, chestplate, helmet].
    let slots = [
        ArmorSlot::Boots,
        ArmorSlot::Leggings,
        ArmorSlot::Chestplate,
        ArmorSlot::Helmet,
    ];
    let contents = inventory.get_armor_contents();
    let mut futures: Vec<Pin<Box<dyn Future<Output = ()> + '_>>> = Vec::with_capacity(4);
    for (slot, stack) in slots.into_iter().zip(contents) {
        if let Some(stack) = stack {
            let inventory = &inventory;
            futures.push(Box::pin(async move {
                if let Some(update) = wear_stack(&stack, durability_loss).await
                    && let Some(current) = slot.get(inventory)
                    && stack.is_similar(current).await
                {
                    slot.set(inventory, update).await;
                }
            }));
        }
    }
    if futures.is_empty() {
        return;
    }
    poll_fn(|cx| {
        let mut index = 0;
        while index < futures.len() {
            if futures[index].as_mut().poll(cx).is_ready() {
                drop(futures.swap_remove(index));
            } else {
                index += 1;
            }
        }
        if futures.is_empty() {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    })
    .await;
}

pub(crate) fn crit_chance(level: u32) -> f64 {
    let level = level.clamp(1, MAX_LEVEL);
    (level - 1) as f64 / (MAX_LEVEL - 1) as f64 * MAX_CRIT_CHANCE
}

fn is_crit(level: u32) -> bool {
    fastrand::f64() < crit_chance(level)
}

pub(crate) fn durability_loss_for_level(level: u32) -> i32 {
    (level.min(MAX_LEVEL) as f32 * DAMAGE_PER_LEVEL) as i32
}
/// Returns the slot update, with an empty slot for broken armor, leaving `stack` unchanged for revalidation.
async fn wear_stack(stack: &ItemStack, durability_loss: i32) -> Option<Option<ItemStack>> {
    let mut damage = 0;
    let mut max_damage = None;
    for component in stack.get_components().await {
        match component.component {
            DataComponent::Damage => damage = decode_durability(&component.value)?,
            DataComponent::MaxDamage => max_damage = Some(decode_durability(&component.value)?),
            _ => {}
        }
    }

    // The host exposes component overrides, so an unmodified stack needs the item default.
    let max_damage = match max_damage {
        Some(value) => value,
        None => vanilla_max_damage(&stack.get_registry_key().await)?,
    };
    if max_damage == 0 {
        return None;
    }
    let Some(new_damage) = damage_armor(damage, max_damage, durability_loss) else {
        return Some(None);
    };
    let updated = stack.clone().await;
    updated
        .set_component(DataComponent::Damage, encode_durability(new_damage))
        .await;
    Some(Some(updated))
}

fn damage_armor(damage: i32, max_damage: i32, durability_loss: i32) -> Option<i32> {
    damage
        .checked_add(durability_loss)
        .filter(|new_damage| *new_damage <= max_damage)
}

fn vanilla_max_damage(key: &str) -> Option<i32> {
    let key = key.strip_prefix("minecraft:").unwrap_or(key);
    if key == "elytra" {
        return Some(432);
    }

    let (material, piece) = key.split_once('_')?;
    let material_multiplier = match material {
        "leather" => 5,
        "golden" => 7,
        "copper" => 11,
        "chainmail" | "iron" => 15,
        "turtle" if piece == "helmet" => 25,
        "diamond" => 33,
        "netherite" => 37,
        _ => return None,
    };
    let piece_durability = match piece {
        "helmet" => 11,
        "chestplate" => 16,
        "leggings" => 15,
        "boots" => 13,
        _ => return None,
    };
    Some(material_multiplier * piece_durability)
}

fn decode_durability(bytes: &[u8]) -> Option<i32> {
    let mut value = 0u32;
    for (index, &byte) in bytes.iter().enumerate() {
        if index == 4 && byte > 0x07 {
            return None;
        }
        value |= u32::from(byte & 0x7f) << (index * 7);
        if byte & 0x80 == 0 {
            return (index + 1 == bytes.len()).then_some(value as i32);
        }
    }
    None
}

fn encode_durability(mut value: i32) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(5);
    while value >= 0x80 {
        bytes.push((value as u8 & 0x7f) | 0x80);
        value >>= 7;
    }
    bytes.push(value as u8);
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn breaks_armor_only_when_remaining_durability_would_be_negative() {
        assert_eq!(damage_armor(149, 250, 100), Some(249));
        assert_eq!(damage_armor(150, 250, 100), Some(250));
        assert_eq!(damage_armor(151, 250, 100), None);
        assert_eq!(damage_armor(i32::MAX, i32::MAX, 1), None);
    }

    #[test]
    fn scales_armor_impact_chance_and_durability_to_level_100() {
        assert_eq!(crit_chance(1), 0.0);
        assert!((crit_chance(100) - MAX_CRIT_CHANCE).abs() < 1e-9);
        assert!((crit_chance(u32::MAX) - MAX_CRIT_CHANCE).abs() < 1e-9);

        assert_eq!(durability_loss_for_level(1), 3);
        assert_eq!(durability_loss_for_level(50), 150);
        assert_eq!(durability_loss_for_level(100), 300);
        assert_eq!(durability_loss_for_level(u32::MAX), 300);
    }

    #[test]
    fn encodes_durability_components_as_varints() {
        assert_eq!(encode_durability(400), [0x90, 0x03]);
        for value in [0, 100, 127, 128, 400, i32::MAX] {
            assert_eq!(decode_durability(&encode_durability(value)), Some(value));
        }
        assert_eq!(decode_durability(&[0x80]), None);
        assert_eq!(decode_durability(&[0xff, 0xff, 0xff, 0xff, 0x08]), None);
    }
}
