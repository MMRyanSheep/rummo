use pumpkin_plugin_api::item_stack::EnchantmentValue;
use pumpkin_plugin_api::{Enchantment, ItemStack};

use crate::enchantments::auto_smelt as auto_smelt_enchant;
use crate::keys::RegistryKey;

pub(crate) const COAL_COST: u8 = 32;

/// Returns whether `key` is an eligible target item for the v1 hidden Auto-Smelt recipe.
pub(crate) fn is_auto_smelt_target_item<'a>(key: impl Into<RegistryKey<'a>>) -> bool {
    key.into().vanilla() == Some("iron_pickaxe")
}

/// Returns whether `key` is the catalyst item for the v1 hidden Auto-Smelt recipe.
pub(crate) fn is_auto_smelt_catalyst<'a>(key: impl Into<RegistryKey<'a>>) -> bool {
    key.into().vanilla() == Some("coal")
}

/// Returns whether the vanilla enchantment list contains Silk Touch.
pub(crate) fn has_silk_touch_enchantment(enchantments: &[EnchantmentValue]) -> bool {
    enchantments
        .iter()
        .any(|entry| entry.enchantment == Enchantment::SilkTouch)
}

/// Checks whether the two forging input stacks match the hidden Auto-Smelt recipe and returns
/// the remaining coal count to keep in the second input slot.
pub(crate) async fn plan_auto_smelt(first: &ItemStack, second: &ItemStack) -> Option<u8> {
    if first.get_count().await != 1 {
        return None;
    }
    if !is_auto_smelt_target_item(&first.get_registry_key().await) {
        return None;
    }
    if !is_auto_smelt_catalyst(&second.get_registry_key().await) {
        return None;
    }
    let remaining_coal = second.get_count().await.checked_sub(COAL_COST)?;
    if auto_smelt_enchant::has_auto_smelt(first).await {
        return None;
    }
    if has_silk_touch_enchantment(&first.get_enchantments().await) {
        return None;
    }
    Some(remaining_coal)
}

/// Clones `original` with all existing components preserved, applies `rummo:auto_smelt`,
/// and enables the enchantment glint override without adding lore or a custom item model.
pub(crate) async fn build_auto_smelt_stack(original: &ItemStack) -> ItemStack {
    let infused = original.clone().await;
    auto_smelt_enchant::apply(&infused).await;
    infused.set_enchantment_glint_override(Some(true)).await;
    infused
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_only_vanilla_iron_pickaxe_and_coal() {
        assert!(is_auto_smelt_target_item("minecraft:iron_pickaxe"));
        assert!(is_auto_smelt_target_item("iron_pickaxe"));
        assert!(!is_auto_smelt_target_item("minecraft:diamond_pickaxe"));
        assert!(!is_auto_smelt_target_item("custom:iron_pickaxe"));

        assert!(is_auto_smelt_catalyst("minecraft:coal"));
        assert!(is_auto_smelt_catalyst("coal"));
        assert!(!is_auto_smelt_catalyst("minecraft:charcoal"));
        assert!(!is_auto_smelt_catalyst("custom:coal"));
    }

    #[test]
    fn detects_silk_touch_in_enchantment_list() {
        let compatible = [
            EnchantmentValue {
                enchantment: Enchantment::Efficiency,
                level: 5,
            },
            EnchantmentValue {
                enchantment: Enchantment::Fortune,
                level: 3,
            },
            EnchantmentValue {
                enchantment: Enchantment::Unbreaking,
                level: 3,
            },
        ];
        assert!(!has_silk_touch_enchantment(&compatible));

        let incompatible = [
            EnchantmentValue {
                enchantment: Enchantment::Efficiency,
                level: 4,
            },
            EnchantmentValue {
                enchantment: Enchantment::SilkTouch,
                level: 1,
            },
        ];
        assert!(has_silk_touch_enchantment(&incompatible));
    }
}
