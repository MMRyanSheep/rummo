use pumpkin_plugin_api::ItemStack;
use pumpkin_plugin_api::enchantment::AttributeModifierSlot;

use super::CustomEnchantmentSpec;
use crate::vanilla_key;

pub(crate) const ID: &str = "rummo:auto_smelt";

pub(crate) const SPEC: CustomEnchantmentSpec = CustomEnchantmentSpec {
    id: ID,
    display_name: "Auto Smelt",
    max_level: 1,
    anvil_cost: 4,
    supported_items: "minecraft:iron_pickaxe",
    weight: 1,
    slots: &[AttributeModifierSlot::MainHand],
    // FIXME(pumpkin-upstream): Pumpkin's `EnchantmentManager` currently stores `exclusive_set`
    // without enforcing it in vanilla anvil or enchanting-table handlers, so Silk Touch mutual
    // exclusion is only enforced in Rummo's forging UI until upstream wires `EnchantmentManager`
    // into anvil/enchanting compatibility checks.
    exclusive_with: &["minecraft:silk_touch"],
};

/// Returns whether `stack` carries the `rummo:auto_smelt` custom enchantment.
pub(crate) async fn has_auto_smelt(stack: &ItemStack) -> bool {
    SPEC.is_present_on(stack).await
}

/// Applies `rummo:auto_smelt` level 1 to `stack`.
pub(crate) async fn apply(stack: &ItemStack) {
    SPEC.apply_to(stack, 1).await;
}

/// Maps smeltable ore drop items to their 1:1 smelted output registry key.
pub(crate) fn smelted_ore_drop(key: &str) -> Option<&'static str> {
    match vanilla_key(key)? {
        "raw_iron" => Some("minecraft:iron_ingot"),
        "raw_gold" => Some("minecraft:gold_ingot"),
        "raw_copper" => Some("minecraft:copper_ingot"),
        "ancient_debris" => Some("minecraft:netherite_scrap"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_smeltable_ore_drops_and_leaves_other_drops_unchanged() {
        assert_eq!(
            smelted_ore_drop("minecraft:raw_iron"),
            Some("minecraft:iron_ingot")
        );
        assert_eq!(smelted_ore_drop("raw_gold"), Some("minecraft:gold_ingot"));
        assert_eq!(
            smelted_ore_drop("minecraft:raw_copper"),
            Some("minecraft:copper_ingot")
        );
        assert_eq!(
            smelted_ore_drop("minecraft:ancient_debris"),
            Some("minecraft:netherite_scrap")
        );

        for non_smeltable in [
            "minecraft:diamond",
            "minecraft:coal",
            "minecraft:emerald",
            "minecraft:lapis_lazuli",
            "minecraft:redstone",
            "minecraft:quartz",
            "minecraft:gold_nugget",
            "minecraft:iron_ore",
            "minecraft:cobblestone",
            "custom:raw_iron",
        ] {
            assert_eq!(smelted_ore_drop(non_smeltable), None, "{non_smeltable}");
        }
    }
}
