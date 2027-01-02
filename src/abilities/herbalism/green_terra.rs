use pumpkin_plugin_api::{Player, text::TextComponent};

use crate::i18n;
use crate::keys::RegistryKey;

pub(crate) fn is_hoe<'a>(key: impl Into<RegistryKey<'a>>) -> bool {
    matches!(
        key.into().vanilla(),
        Some(
            "wooden_hoe"
                | "stone_hoe"
                | "copper_hoe"
                | "iron_hoe"
                | "golden_hoe"
                | "diamond_hoe"
                | "netherite_hoe"
        )
    )
}

// FIXME(pumpkin-upstream): Green Terra's block-break triple-drop bonus depends on
// `BlockDropItemEvent`, which is unfinished upstream, so it does not take effect when
// breaking plants/crops yet (Green Thumb right-click block conversion and
// `PlayerHarvestBlockEvent` harvests are unaffected).
pub(crate) fn activate_green_terra(player: &Player) -> bool {
    let messages = i18n::for_player(player);
    player.show_actionbar(TextComponent::text(
        messages.text("ability.green_terra.activated"),
    ));
    true
}

pub(crate) fn deactivate_green_terra(player: &Player) {
    let messages = i18n::for_player(player);
    player.show_actionbar(TextComponent::text(
        messages.text("ability.green_terra.expired"),
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_all_vanilla_hoes() {
        for key in [
            "wooden_hoe",
            "minecraft:wooden_hoe",
            "minecraft:stone_hoe",
            "minecraft:copper_hoe",
            "minecraft:iron_hoe",
            "minecraft:golden_hoe",
            "minecraft:diamond_hoe",
            "minecraft:netherite_hoe",
        ] {
            assert!(is_hoe(key), "{key}");
        }

        for key in [
            "minecraft:diamond_pickaxe",
            "minecraft:wheat_seeds",
            "custom:diamond_hoe",
        ] {
            assert!(!is_hoe(key), "{key}");
        }
    }
}
